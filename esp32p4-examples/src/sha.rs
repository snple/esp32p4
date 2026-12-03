//! SHA accelerator against known-answer digests, then a throughput number.
//!
//! Every expectation below came from the host's `hashlib`/OpenSSL, so the board
//! is compared against an independent implementation:
//!
//! | What | Covers |
//! |------|--------|
//! | `"abc"` and the empty message, all seven modes | the classic FIPS 180-4 vectors |
//! | one 1000-byte message, all seven modes | multi-block hashing, 64- and 128-byte blocks |
//! | 55/56/63/64/65 and 111/112/127/128/129 bytes | where the padding needs a second block, for both block sizes |
//! | the same message fed in 1-, 3-, 7- and 64-byte pieces | `Hasher`'s buffering against the one-shot path |
//!
//! ```text
//! cargo run --release --bin sha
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
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::sha::{Hash, MAX_DIGEST_BYTES, Sha};
use esp32p4_hal::systimer::{Systimer, Unit0};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

const MODES: [(&str, Hash); 7] = [
    ("SHA-1", Hash::Sha1),
    ("SHA-224", Hash::Sha224),
    ("SHA-256", Hash::Sha256),
    ("SHA-384", Hash::Sha384),
    ("SHA-512", Hash::Sha512),
    ("SHA-512/224", Hash::Sha512_224),
    ("SHA-512/256", Hash::Sha512_256),
];

/// `"abc"`.
const KAT_ABC: [&str; 7] = [
    "a9993e364706816aba3e25717850c26c9cd0d89d",
    "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7",
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
    "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
    "4634270f707b6a54daae7530460842e20e37ed265ceee9a43e8924aa",
    "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23",
];

/// The empty message.
const KAT_EMPTY: [&str; 7] = [
    "da39a3ee5e6b4b0d3255bfef95601890afd80709",
    "d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f",
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b",
    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
    "6ed0dd02806fa89e25de060c19d3ac86cabb87d6a0ddd05c333b84f4",
    "c672b8d1ef56ed28ab87c3622c5114069bdd3ad7b8f9737498d0c01ecef0967a",
];

/// 1000 bytes, `data[i] == i as u8`.
const KAT_1000: [&str; 7] = [
    "af0b191c2de46fe13fe0908f5a6a4e90e0cafc46",
    "fd2f31945f10f2e0b559d19c56adc4cddfa4c68f38c77093a9cb8b0c",
    "a8af099bf2e878609558dbf69d8f88f4a31040a8cf84b549a0cfa912f12ffc3f",
    "cfe84a17cb1c1c9d4e7d1b1f5e7aee4ba0fa7ccaafe00c80b20b94ef4250ecae24321940e3e66510732fe32f386e4cc7",
    "6cd2eda9bf9c0597129029b0054b81e433f6b8b7b499a75eb705efd74bac194149835b1d1a14c48be696e4d588456d512a22eae7aa1b57be2b56eae7d35e08cb",
    "ca98f9810ed6d8944fa0bd3021a61e945b6c70a974d2051f592a89f8",
    "2c1f30472e8d215c59a25e1f9f4534da577c7b8278197e968d95ca43fd28e38a",
];

/// Digest of `data[..len]` for the lengths around a 64-byte block boundary.
const PAD_256: [(usize, &str); 5] = [
    (55, "463eb28e72f82e0a96c0a4cc53690c571281131f672aa229e0d45ae59b598b59"),
    (56, "da2ae4d6b36748f2a318f23e7ab1dfdf45acdc9d049bd80e59de82a60895f562"),
    (63, "29af2686fd53374a36b0846694cc342177e428d1647515f078784d69cdb9e488"),
    (64, "fdeab9acf3710362bd2658cdc9a29e8f9c757fcf9811603a8c447cd1d9151108"),
    (65, "4bfd2c8b6f1eec7a2afeb48b934ee4b2694182027e6d0fc075074f2fabb31781"),
];

/// Digest of `data[..len]` for the lengths around a 128-byte block boundary.
const PAD_512: [(usize, &str); 5] = [
    (111, "a1a111449b198d9b1f538bad7f3fc1022b3a5b1a5e90a0bc860de8512746cbc31599e6c834de3a3235327af0b51ff57bf7acf1974a73014d9c3953812edc7c8d"),
    (112, "c5fbd731d19d2ae1180f001be72c2c1aaba1d7b094b3748880e24593b8e117a750e11c1bd867cc2f96dace8c8b74abd2d5c4f236be444e77d30d1916174070b9"),
    (127, "eab89674feaa34e27aebeeff3c0a4d70070bb872d5e9f186cf1dbbdee517b6e35724d629ff025a5b07185e911ada7e3c8acf830aa0e4f71777bd2d44f504f7f0"),
    (128, "1dffd5e3adb71d45d2245939665521ae001a317a03720a45732ba1900ca3b8351fc5c9b4ca513eba6f80bc7b1d1fdad4abd13491cb824d61b08d8c0e1561b3f7"),
    (129, "1d9da57fbbdab09afb3506ab2d223d06109d65c1c8ad197f50138f714bc4c3f2fe5787922639c680acad1c651f955990425954ce2cba0c5cc83f2667d878eb0f"),
];

fn digit(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0xff,
    }
}

/// Compares a digest against a hex expectation, one byte at a time.
fn matches(digest: &[u8], expected: &str) -> bool {
    let bytes = expected.as_bytes();
    if digest.len() * 2 != bytes.len() {
        return false;
    }
    digest.iter().enumerate().all(|(index, &byte)| {
        (digit(bytes[index * 2]) << 4 | digit(bytes[index * 2 + 1])) == byte
    })
}

/// Hashes `big` with a 256- and a 512-bit-block mode and prints the rates.
///
/// Timed on `SYSTIMER`, whose 16 MHz comes from the crystal: `mtime`, which
/// `delay::micros` reads, ticks at the CPU clock, so it cannot compare two CPU
/// frequencies against each other.
fn measure(
    sha: &Sha,
    serial: &mut UsbSerialJtag,
    clock: &Unit0,
    label: &str,
    big: &[u8],
    digest: &mut [u8; MAX_DIGEST_BYTES],
) {
    for (name, mode) in [("SHA-256", Hash::Sha256), ("SHA-512", Hash::Sha512)] {
        let start = clock.micros();
        sha.digest(mode, big, digest);
        let elapsed = core::cmp::max(clock.micros() - start, 1);
        let _ = writeln!(
            serial,
            "{label}: {name} {} bytes in {elapsed} us, {}.{} MB/s",
            big.len(),
            big.len() as u64 / elapsed as u64,
            (big.len() as u64 * 10 / elapsed as u64) % 10
        );
    }
}

struct Tally {
    checks: u32,
    failures: u32,
}

impl Tally {
    fn check(&mut self, ok: bool) {
        self.checks += 1;
        if !ok {
            self.failures += 1;
        }
    }
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    let sha = Sha::init(dp.SHA, &dp.HP_SYS_CLKRST);
    let systimer = Systimer::init(dp.SYSTIMER);
    systimer.unit0.start();
    let mut tally = Tally {
        checks: 0,
        failures: 0,
    };
    let mut digest = [0u8; MAX_DIGEST_BYTES];

    let _ = writeln!(serial, "SHA version {:#010x}", sha.version());

    // --- the classic vectors -------------------------------------------------
    for (index, (name, mode)) in MODES.iter().enumerate() {
        let abc = matches(sha.digest(*mode, b"abc", &mut digest), KAT_ABC[index]);
        let empty = matches(sha.digest(*mode, b"", &mut digest), KAT_EMPTY[index]);
        tally.check(abc && empty);
        let _ = writeln!(
            serial,
            "{name}: \"abc\" {abc}, empty {empty} ({} bytes)",
            mode.digest_bytes()
        );
    }

    // --- a multi-block message ----------------------------------------------
    let mut data = [0u8; 1000];
    for (index, byte) in data.iter_mut().enumerate() {
        *byte = index as u8;
    }
    for (index, (name, mode)) in MODES.iter().enumerate() {
        let ok = matches(sha.digest(*mode, &data, &mut digest), KAT_1000[index]);
        tally.check(ok);
        let _ = writeln!(serial, "{name}: 1000 bytes {ok}");
    }

    // --- where the padding needs a second block ------------------------------
    for (len, expected) in PAD_256 {
        let ok = matches(
            sha.digest(Hash::Sha256, &data[..len], &mut digest),
            expected,
        );
        tally.check(ok);
        let _ = writeln!(serial, "SHA-256 {len} bytes {ok}");
    }
    for (len, expected) in PAD_512 {
        let ok = matches(
            sha.digest(Hash::Sha512, &data[..len], &mut digest),
            expected,
        );
        tally.check(ok);
        let _ = writeln!(serial, "SHA-512 {len} bytes {ok}");
    }

    // --- streaming in odd-sized pieces --------------------------------------
    for (index, (name, mode)) in MODES.iter().enumerate() {
        let mut ok = true;
        for piece in [1usize, 3, 7, 64, 129] {
            let mut hasher = sha.hasher(*mode);
            for chunk in data.chunks(piece) {
                hasher.update(chunk);
            }
            let mut streamed = [0u8; MAX_DIGEST_BYTES];
            ok &= matches(hasher.finish(&mut streamed), KAT_1000[index]);
        }
        tally.check(ok);
        let _ = writeln!(serial, "{name}: streamed in 1/3/7/64/129-byte pieces {ok}");
    }

    // --- throughput ----------------------------------------------------------
    // Measured twice — at the rate the bootloader left behind and at the CPLL's
    // top step — because the block's clock follows the CPU's.
    const SIZE: usize = 16 * 1024;
    let mut big = [0u8; SIZE];
    for (index, byte) in big.iter_mut().enumerate() {
        *byte = index as u8;
    }

    measure(
        &sha,
        &mut serial,
        &systimer.unit0,
        "boot clock",
        &big,
        &mut digest,
    );

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let boot_mhz = clocks.cpu_hz() / 1_000_000;
    let cpll_mhz = clocks.sources().cpll_hz / 1_000_000;
    if cpll_mhz > boot_mhz {
        // SAFETY: the CPLL is already at `cpll_hz` and gated on, and the chain
        // the switch builds keeps MEM at CPU/2 and APB at CPU/4, which the flash
        // and every other peripheral here were already running at or below.
        unsafe { clocks.set_cpu_frequency(cpll_mhz) };
    }
    let _machine_timer = MachineTimer::init(cpll_mhz * 1_000_000);
    let _ = writeln!(
        serial,
        "CPU {boot_mhz} MHz -> {} MHz",
        clocks.cpu_hz() / 1_000_000
    );
    measure(
        &sha,
        &mut serial,
        &systimer.unit0,
        "top clock",
        &big,
        &mut digest,
    );

    let _ = writeln!(
        serial,
        "{} checks, {} failed, verdict: {}",
        tally.checks,
        tally.failures,
        if tally.failures == 0 { "ok" } else { "FAILED" }
    );

    loop {
        delay::delay_ms(1_000);
    }
}
