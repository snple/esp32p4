//! ECC accelerator against known-answer vectors on all three curves.
//!
//! Every expectation came from an elliptic-curve implementation on the host, so
//! the board is compared against something independent:
//!
//! | Check | Covers |
//! |-------|--------|
//! | `1 * G` | operand memories, limb order, curve selection |
//! | `2 * G`, `k * G` | the multiplication itself, P-192/P-256/P-384 |
//! | `G + 2G` | point addition, with `2G` lifted to Jacobian (`Z = 1`) |
//! | verify `G`, verify `(Gx, Gy ^ 1)` | a point on and off the curve |
//! | `A * B mod n`, `A / B mod n` | the modular modes |
//! | `k * G` in Jacobian, converted with `mod_div`/`mod_mul mod p` | the Jacobian mode and the field arithmetic together |
//!
//! The scalars, keys and modular operands are `random.randrange` with the seed
//! `20261204`.
//!
//! ```text
//! cargo run --release --bin ecc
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
use esp32p4_hal::ecc::{Curve, Ecc, ModBase};
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Limbs in the widest coordinate the block takes.
const MAX_WORDS: usize = 12;

/// One curve's vectors.
struct CurveCase {
    name: &'static str,
    curve: Curve,
    gx: &'static str,
    gy: &'static str,
    k: &'static str,
    kx: &'static str,
    ky: &'static str,
    x2: &'static str,
    y2: &'static str,
    x3: &'static str,
    y3: &'static str,
    a: &'static str,
    b: &'static str,
    prod: &'static str,
    quot: &'static str,
}

const CASES: [CurveCase; 3] = [
    CurveCase {
        name: "P-192",
        curve: Curve::P192,
        gx: "188da80eb03090f67cbf20eb43a18800f4ff0afd82ff1012",
        gy: "07192b95ffc8da78631011ed6b24cdd573f977a11e794811",
        k: "3440b0841534f73a5a486531020173e07d81d544bb08d0de",
        kx: "2b662fe223c8582c144da5cd186c8a940879fc6ca9d8bee2",
        ky: "5e0021c14245077c6c041fba9e85b4bf18896a3ac0328039",
        x2: "dafebf5828783f2ad35534631588a3f629a70fb16982a888",
        y2: "dd6bda0d993da0fa46b27bbc141b868f59331afa5c7e93ab",
        x3: "76e32a2557599e6edcd283201fb2b9aadfd0d359cbb263da",
        y3: "782c37e372ba4520aa62e0fed121d49ef3b543660cfd05fd",
        a: "d57b64f787280717fd9ca09719a06ba02c21a4b6c51a1991",
        b: "a484f1748d2ab5402d0705275f3f9a0c34262e598f6d470e",
        prod: "b5836d6fcbe21a0d5a449b2db01a5604a9b45c6ef127e2b2",
        quot: "7d343d08ae5ddda53dd283d2e510aef966800cdf90ddb295",
    },
    CurveCase {
        name: "P-256",
        curve: Curve::P256,
        gx: "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        gy: "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        k: "97cf927fe49ba9ed1376fc15a0aa01205f27112a0563b46be15dd35f55dc1ef3",
        kx: "3235f4002958f23b01177e7d0ac8294f3340f3e038bcebd7a3fbb0bd3f5a6a18",
        ky: "5f014c4c61a93c4a0f5085ef231a1e93c5ecbec1e54fe08dfbc34e309e7da9b7",
        x2: "7cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978",
        y2: "07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1",
        x3: "5ecbe4d1a6330a44c8f7ef951d4bf165e6c6b721efada985fb41661bc6e7fd6c",
        y3: "8734640c4998ff7e374b06ce1a64a2ecd82ab036384fb83d9a79b127a27d5032",
        a: "96f6ebf160890d93f02891c9b0ecd31fe4ff5cd52e6064425f3d5012f8a88030",
        b: "00a1c69e323b0ef96625029af578d8ed8d43c942802afab277a35c3a021be320",
        prod: "857be7ac74b48edc081e795cf38ad051a5e7eb2284bbd9755acd2cb63fedcc97",
        quot: "2f3d8025fc4e74efa3facedbb345364e569af1031018ed09f5f6b352bfbb7230",
    },
    CurveCase {
        name: "P-384",
        curve: Curve::P384,
        gx: "aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7",
        gy: "3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f",
        k: "1405dc3a332b333cb5755b6f92b043d30b8670cc7fc5fb8e29aaf9b1c8f1b0e4449c96c4e47be0224bfa882290acc7ab",
        kx: "3e23895c0ce6c1eb87f252b894d8b4b899b8241e2e36cb297d471e710c942ce8ed4520426bd53cb9ebd43dfa29a6f964",
        ky: "5820d765226ab9cb3ee85baf579c2af5dd14243fb4b759f231e6775188c64f9dfb961dfa308a35cf5eb1dc70c3f2a80f",
        x2: "08d999057ba3d2d969260045c55b97f089025959a6f434d651d207d19fb96e9e4fe0e86ebe0e64f85b96a9c75295df61",
        y2: "8e80f1fa5b1b3cedb7bfe8dffd6dba74b275d875bc6cc43e904e505f256ab4255ffd43e94d39e22d61501e700a940e80",
        x3: "077a41d4606ffa1464793c7e5fdc7d98cb9d3910202dcd06bea4f240d3566da6b408bbae5026580d02d7e5c70500c831",
        y3: "c995f7ca0b0c42837d0bbe9602a9fc998520b41c85115aa5f7684c0edc111eacc24abd6be4b5d298b65f28600a2f1df1",
        a: "33cee0b6631418043005169796f26acb935e320b435354c1fc13609af52b1617d9604d41eed966b00463893efc6ae0e6",
        b: "7320887f0d8fa442117bd4e6c6d836a7b0099b6a03e6cc1821edafa6388b6bc5c5a6eeeffa50595d8ac606ad9b6f2b17",
        prod: "a039b1e2f3a0c991b0a9eb2e46ff7e2e8803ddfad692aa01cc4f21cc3a24088050cdde6c10b6fadfcc7e8e92bc88e566",
        quot: "1341800390a10f31d5ad9dacfe703030f5e324346bc6c58ed371d3fb82804c94dc3f5c6ee2c981303b5ae7ed28c491af",
    },];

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
fn check_curve(ecc: &Ecc, serial: &mut UsbSerialJtag, case: &CurveCase) {
    let words = case.curve.words();
    let mut gx = [0u32; MAX_WORDS];
    let mut gy = [0u32; MAX_WORDS];
    let mut k = [0u32; MAX_WORDS];
    let mut kx = [0u32; MAX_WORDS];
    let mut ky = [0u32; MAX_WORDS];
    let mut x2 = [0u32; MAX_WORDS];
    let mut y2 = [0u32; MAX_WORDS];
    let mut x3 = [0u32; MAX_WORDS];
    let mut y3 = [0u32; MAX_WORDS];
    let mut a = [0u32; MAX_WORDS];
    let mut b = [0u32; MAX_WORDS];
    let mut prod = [0u32; MAX_WORDS];
    let mut quot = [0u32; MAX_WORDS];

    limbs(case.gx, &mut gx);
    limbs(case.gy, &mut gy);
    limbs(case.k, &mut k);
    limbs(case.kx, &mut kx);
    limbs(case.ky, &mut ky);
    limbs(case.x2, &mut x2);
    limbs(case.y2, &mut y2);
    limbs(case.x3, &mut x3);
    limbs(case.y3, &mut y3);
    limbs(case.a, &mut a);
    limbs(case.b, &mut b);
    limbs(case.prod, &mut prod);
    limbs(case.quot, &mut quot);

    let mut qx = [0u32; MAX_WORDS];
    let mut qy = [0u32; MAX_WORDS];
    let mut qz = [0u32; MAX_WORDS];
    let mut got = [0u32; MAX_WORDS];
    let one = {
        let mut one = [0u32; MAX_WORDS];
        one[0] = 1;
        one
    };
    let two = {
        let mut two = [0u32; MAX_WORDS];
        two[0] = 2;
        two
    };

    let mut results: [(&str, bool); 8] = [("", false); 8];

    results[0].0 = "1*G";
    results[0].1 = ecc.point_mul(case.curve, &one[..words], &gx, &gy, &mut qx, &mut qy)
        && qx[..words] == gx[..words]
        && qy[..words] == gy[..words];

    results[1].0 = "2*G";
    results[1].1 = ecc.point_mul(case.curve, &two[..words], &gx, &gy, &mut qx, &mut qy)
        && qx[..words] == x2[..words]
        && qy[..words] == y2[..words];

    let started = delay::micros();
    results[2].0 = "k*G";
    results[2].1 = ecc.point_mul(case.curve, &k[..words], &gx, &gy, &mut qx, &mut qy)
        && qx[..words] == kx[..words]
        && qy[..words] == ky[..words];
    let elapsed = delay::micros() - started;

    results[3].0 = "add";
    results[3].1 = ecc.point_add(case.curve, &gx, &gy, &x2, &y2, &one, &mut qx, &mut qy)
        && qx[..words] == x3[..words]
        && qy[..words] == y3[..words];

    results[4].0 = "verify";
    let mut off = gy;
    off[0] ^= 1;
    results[4].1 =
        ecc.verify(case.curve, &gx, &gy) == Some(true) && ecc.verify(case.curve, &gx, &off) == Some(false);

    results[5].0 = "modmul";
    results[5].1 =
        ecc.mod_mul(case.curve, ModBase::N, &a, &b, &mut got) && got[..words] == prod[..words];

    results[6].0 = "moddiv";
    results[6].1 =
        ecc.mod_div(case.curve, ModBase::N, &a, &b, &mut got) && got[..words] == quot[..words];

    results[7].0 = "jacobian";
    let ok = ecc.point_mul_jacobian(case.curve, &k[..words], &gx, &gy, &mut qx, &mut qy, &mut qz);
    if ok {
        let mut zinv = [0u32; MAX_WORDS];
        let mut zinv2 = [0u32; MAX_WORDS];
        let mut zinv3 = [0u32; MAX_WORDS];
        let mut affine_x = [0u32; MAX_WORDS];
        let mut affine_y = [0u32; MAX_WORDS];
        let mut ok = ecc.mod_div(case.curve, ModBase::P, &one, &qz, &mut zinv);
        ok &= ecc.mod_mul(case.curve, ModBase::P, &zinv, &zinv, &mut zinv2);
        ok &= ecc.mod_mul(case.curve, ModBase::P, &zinv2, &zinv, &mut zinv3);
        ok &= ecc.mod_mul(case.curve, ModBase::P, &qx, &zinv2, &mut affine_x);
        ok &= ecc.mod_mul(case.curve, ModBase::P, &qy, &zinv3, &mut affine_y);
        results[7].1 =
            ok && affine_x[..words] == kx[..words] && affine_y[..words] == ky[..words];
    }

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
        "{:<6} {:>2} words  {} of 8  k*G {} us  {}\r\n",
        case.name,
        words,
        passes,
        elapsed,
        text
    );
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let ecc = Ecc::init(dp.ECC, &dp.HP_SYS_CLKRST, &dp.HP_SYS);

    // The machine timer starts at a conservative rate; take the real one so the
    // microsecond counts below are worth reading.
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let _machine_timer = MachineTimer::init(clocks.cpu_hz());

    let _ = writeln!(
        serial,
        "\r\nECC accelerator, CPU {} MHz\r\n",
        clocks.cpu_hz() / 1_000_000
    );

    for case in &CASES {
        check_curve(&ecc, &mut serial, case);
    }

    loop {
        delay::delay_ms(1_000);
    }
}
