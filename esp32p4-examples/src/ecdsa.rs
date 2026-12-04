//! ECDSA signature verification against known-answer vectors on all three curves.
//!
//! The block only verifies on this chip, and every input - `z`, the signature,
//! the public key - comes from software, so nothing here touches the eFuse. The
//! expected answers were produced with a plain Python implementation of the
//! curve arithmetic; the signatures were checked in that same code before being
//! pasted in.
//!
//! | Check | Covers |
//! |-------|--------|
//! | one good signature per curve | operands, limb order, curve selection, result bit |
//! | `z`, `r`, `s` each with one bit flipped | the verification itself |
//! | the public key replaced by `2G` | `Qx`/`Qy` are used |
//! | `r = 0`, `s = 0`, `r = n`, `s = n` | range rejection |
//! | `ECC.SECURITY_MODE` before and after | the operation resets the blocks it borrows |
//!
//! The private keys are fixed (`0x1234...`, the RFC 6979 P-256 key, `0x1a2b...`),
//! the nonces are fixed too, and the message is `"hello esp32p4"`.
//!
//! ```text
//! cargo run --release --bin ecdsa
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::ecc::{Curve, Ecc};
use esp32p4_hal::ecdsa::Ecdsa;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Limbs in the widest coordinate the block takes.
const MAX_WORDS: usize = 12;

/// One curve's vectors, big-endian hex as printed by the host.
struct CurveCase {
    name: &'static str,
    curve: Curve,
    z: &'static str,
    r: &'static str,
    s: &'static str,
    qx: &'static str,
    qy: &'static str,
    gx: &'static str,
    gy: &'static str,
    x2: &'static str,
    y2: &'static str,
    n: &'static str,
}

const CASES: [CurveCase; 3] = [
    CurveCase {
        name: "P-192",
        curve: Curve::P192,
        z: "a21b2918aebf8b7dc49d07010e534f6332abded532fc50da",
        r: "bd09a598ef5b5513061fd0e857ad6fd16c32506369691f66",
        s: "73bc423141ca1929e0972156e3b885503954cb7d9be023fa",
        qx: "8afdc40d07d2f95b5ec4faba9a512aaf29f5dad35ac18136",
        qy: "7e558a42b43301df12e4fd026e6814af2021d3760b656d33",
        gx: "188da80eb03090f67cbf20eb43a18800f4ff0afd82ff1012",
        gy: "07192b95ffc8da78631011ed6b24cdd573f977a11e794811",
        x2: "dafebf5828783f2ad35534631588a3f629a70fb16982a888",
        y2: "dd6bda0d993da0fa46b27bbc141b868f59331afa5c7e93ab",
        n: "ffffffffffffffffffffffff99def836146bc9b1b4d22831",
    },
    CurveCase {
        name: "P-256",
        curve: Curve::P256,
        z: "a21b2918aebf8b7dc49d07010e534f6332abded532fc50da4b6ae551179e51b9",
        r: "6af71b0a16b7a2fb965c4d053168aa2a6b4e81a28135adaeb898c3100183d73b",
        s: "beb94b1574391ce497e46dee0881f59eea27bf73bc170fa8026320b06542f0d7",
        qx: "60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6",
        qy: "7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299",
        gx: "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        gy: "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        x2: "7cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978",
        y2: "07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1",
        n: "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
    },
    CurveCase {
        name: "P-384",
        curve: Curve::P384,
        z: "4db9ccbefbc7389b3c92b14fad79fad20b81f694aeddc7555986b86a0e5510b46e6cf9d5e8134e984150ac065c3d9118",
        r: "a02605c92ac8278ee1c011896b901eac71aec9c7ef69aa08b398db6e998a87d6075d9d4385f0b73f358404358342c249",
        s: "a844bdd5d57f71ab5e88fad1e52bef6f79d271fe4fb672f422bd70298dcdb3bd7cc82a099939cefc0626339bf653833e",
        qx: "3b6fadc593b6aa1c923504f4df72cd21ebb3040ade0689642572d19174c43ed577ccfbd14f5061b5b6d396eaabdea79e",
        qy: "2f233f700ff9e53886f23db9279c0ffcb01bc3451ec63e5bb72267a8a46778075788b02fc55d25678ff2a13f684e340a",
        gx: "aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7",
        gy: "3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f",
        x2: "08d999057ba3d2d969260045c55b97f089025959a6f434d651d207d19fb96e9e4fe0e86ebe0e64f85b96a9c75295df61",
        y2: "8e80f1fa5b1b3cedb7bfe8dffd6dba74b275d875bc6cc43e904e505f256ab4255ffd43e94d39e22d61501e700a940e80",
        n: "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
    },
];

/// Turns a big-endian hex string into little-endian limbs, returning the count.
fn limbs(hex: &str, out: &mut [u32; MAX_WORDS]) -> usize {
    out.fill(0);
    let mut written = 0;
    let mut end = hex.len();
    while end > 0 && written < out.len() {
        let start = end.saturating_sub(8);
        let mut value = 0u32;
        for byte in hex[start..end].bytes() {
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                other => panic!("not a hex digit: {}", other as char),
            };
            value = (value << 4) | digit as u32;
        }
        out[written] = value;
        written += 1;
        end = start;
    }
    written
}

/// Runs every check for one curve and prints which ones passed.
fn check_curve(ecdsa: &Ecdsa, serial: &mut UsbSerialJtag, case: &CurveCase) {
    let words = case.curve.words();
    let mut z = [0u32; MAX_WORDS];
    let mut r = [0u32; MAX_WORDS];
    let mut s = [0u32; MAX_WORDS];
    let mut qx = [0u32; MAX_WORDS];
    let mut qy = [0u32; MAX_WORDS];
    let mut gx = [0u32; MAX_WORDS];
    let mut gy = [0u32; MAX_WORDS];
    let mut x2 = [0u32; MAX_WORDS];
    let mut y2 = [0u32; MAX_WORDS];
    let mut n = [0u32; MAX_WORDS];

    limbs(case.z, &mut z);
    limbs(case.r, &mut r);
    limbs(case.s, &mut s);
    limbs(case.qx, &mut qx);
    limbs(case.qy, &mut qy);
    limbs(case.gx, &mut gx);
    limbs(case.gy, &mut gy);
    limbs(case.x2, &mut x2);
    limbs(case.y2, &mut y2);
    limbs(case.n, &mut n);

    let zero = [0u32; MAX_WORDS];
    let mut results: [(&str, bool); 9] = [("", false); 9];

    let started = delay::micros();
    results[0].0 = "good";
    results[0].1 = ecdsa.verify(case.curve, &z, &r, &s, &qx, &qy) == Some(true);
    let elapsed = delay::micros() - started;

    let mut bad_z = z;
    bad_z[0] ^= 1;
    results[1].0 = "bad z";
    results[1].1 = ecdsa.verify(case.curve, &bad_z, &r, &s, &qx, &qy) == Some(false);

    let mut bad_r = r;
    bad_r[0] ^= 1;
    results[2].0 = "bad r";
    results[2].1 = ecdsa.verify(case.curve, &z, &bad_r, &s, &qx, &qy) == Some(false);

    let mut bad_s = s;
    bad_s[0] ^= 1;
    results[3].0 = "bad s";
    results[3].1 = ecdsa.verify(case.curve, &z, &r, &bad_s, &qx, &qy) == Some(false);

    results[4].0 = "bad Q";
    results[4].1 = ecdsa.verify(case.curve, &z, &r, &s, &x2, &y2) == Some(false);

    results[5].0 = "r=0";
    results[5].1 = ecdsa.verify(case.curve, &z, &zero, &s, &qx, &qy) == Some(false);

    results[6].0 = "s=0";
    results[6].1 = ecdsa.verify(case.curve, &z, &r, &zero, &qx, &qy) == Some(false);

    results[7].0 = "r=n";
    results[7].1 = ecdsa.verify(case.curve, &z, &n, &s, &qx, &qy) == Some(false);

    results[8].0 = "s=n";
    results[8].1 = ecdsa.verify(case.curve, &z, &r, &n, &qx, &qy) == Some(false);

    let mut passes = 0u32;
    let mut line = [0u8; 96];
    let mut len = 0;
    for (name, ok) in results.iter() {
        if *ok {
            passes += 1;
        }
        for byte in name.bytes() {
            line[len] = byte;
            len += 1;
        }
        line[len] = b' ';
        len += 1;
        line[len] = if *ok { b'+' } else { b'-' };
        len += 1;
        line[len] = b' ';
        len += 1;
    }
    let text = core::str::from_utf8(&line[..len]).unwrap_or("?");
    let _ = writeln!(
        serial,
        "{:<6} {:>2} words  {} of 9  verify {} us  {}\r\n",
        case.name, words, passes, elapsed, text
    );
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let ecc = Ecc::init(dp.ECC, &dp.HP_SYS_CLKRST, &dp.HP_SYS);
    let ecdsa = Ecdsa::init(dp.ECDSA, &dp.HP_SYS_CLKRST);

    // The machine timer starts at a conservative rate; take the real one so the
    // microsecond counts below are worth reading.
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let _machine_timer = MachineTimer::init(clocks.cpu_hz());

    let _ = writeln!(
        serial,
        "\r\nECDSA verification, CPU {} MHz, no eFuse key involved\r\n",
        clocks.cpu_hz() / 1_000_000
    );

    // An operation occupies the ECC accelerator and resets it when it is done,
    // so a setting made before the verification should be gone after it.
    ecc.set_constant_time(false);
    let before = ecc.regs().mult_conf.security_mode();

    for case in &CASES {
        check_curve(&ecdsa, &mut serial, case);
    }

    let after = ecc.regs().mult_conf.security_mode();
    let _ = writeln!(
        serial,
        "\r\nECC SECURITY_MODE before {} after {} (reset default is 1)\r\n",
        before, after
    );

    loop {
        delay::delay_ms(1_000);
    }
}
