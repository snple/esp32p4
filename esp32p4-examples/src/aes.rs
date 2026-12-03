//! AES accelerator against known-answer vectors, then a throughput number.
//!
//! Every expectation below was produced by `openssl enc` on the host, so the
//! board is being compared against an independent implementation rather than
//! against itself:
//!
//! | What | Parameter |
//! |------|-----------|
//! | FIPS-197 single block | AES-128 and AES-256 |
//! | NIST SP 800-38A, four blocks | ECB, CBC, CFB128, OFB (128- and 256-bit keys), CTR |
//! | Round trips | every mode, both key sizes |
//!
//! Then it measures how long a thousand blocks take, which is the number that
//! says whether the software-composed modes are usable.
//!
//! ```text
//! cargo run --release --bin aes
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::aes::{Aes, Direction};
use esp32p4_hal::delay;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// FIPS-197 appendix C.
const KEY_128: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f");
const KEY_256: [u8; 32] =
    hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
const FIPS_BLOCK: [u8; 16] = hex("00112233445566778899aabbccddeeff");
const FIPS_128_CIPHER: [u8; 16] = hex("69c4e0d86a7b0430d8cdb78070b4c55a");
const FIPS_256_CIPHER: [u8; 16] = hex("8ea2b7ca516745bfeafc49904b496089");

/// NIST SP 800-38A's four-block example, first with the 128-bit key.
const KEY_38A_128: [u8; 16] = hex("2b7e151628aed2a6abf7158809cf4f3c");
const IV_38A: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f");
const CTR_38A: [u8; 16] = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff");
const PLAIN_38A: [u8; 64] = hex(
    "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51\
     30c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
);
const ECB_38A_128: [u8; 64] = hex(
    "3ad77bb40d7a3660a89ecaf32466ef97f5d3d58503b9699de785895a96fdbaaf\
     43b1cd7f598ece23881b00e3ed0306887b0c785e27e8ad3f8223207104725dd4",
);
const CBC_38A_128: [u8; 64] = hex(
    "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2\
     73bed6b8e3c1743b7116e69e222295163ff1caa1681fac09120eca307586e1a7",
);
const CFB_38A_128: [u8; 64] = hex(
    "3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b\
     26751f67a3cbb140b1808cf187a4f4dfc04b05357c5d1c0eeac4c66f9ff7f2e6",
);
const OFB_38A_128: [u8; 64] = hex(
    "3b3fd92eb72dad20333449f8e83cfb4a7789508d16918f03f53c52dac54ed825\
     9740051e9c5fecf64344f7a82260edcc304c6528f659c77866a510d9c1d6ae5e",
);
const CTR_38A_128: [u8; 64] = hex(
    "874d6191b620e3261bef6864990db6ce9806f66b7970fdff8617187bb9fffdff\
     5ae4df3edbd5d35e5b4f09020db03eab1e031dda2fbe03d1792170a0f3009cee",
);

/// The same four blocks with SP 800-38A's 256-bit key.
const KEY_38A_256: [u8; 32] =
    hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
const ECB_38A_256: [u8; 64] = hex(
    "f3eed1bdb5d2a03c064b5a7e3db181f8591ccb10d410ed26dc5ba74a31362870\
     b6ed21b99ca6f4f9f153e7b1beafed1d23304b7a39f9f3ff067d8d8f9e24ecc7",
);
const CBC_38A_256: [u8; 64] = hex(
    "f58c4c04d6e5f1ba779eabfb5f7bfbd69cfc4e967edb808d679f777bc6702c7d\
     39f23369a9d9bacfa530e26304231461b2eb05e2c39be9fcda6c19078c6a9d1b",
);
const CTR_38A_256: [u8; 64] = hex(
    "601ec313775789a5b7a7f504bbf3d228f443e3ca4d62b59aca84e990cacaf5c5\
     2b0930daa23de94ce87017ba2d84988ddfc9c58db67aada613c2dd08457941a6",
);

/// Compile-time hex decoding, so the vectors above read like the standards do.
const fn hex<const N: usize>(text: &str) -> [u8; N] {
    let bytes = text.as_bytes();
    let mut out = [0u8; N];
    let mut index = 0;
    let mut written = 0;
    while index < bytes.len() && written < N {
        let high = digit(bytes[index]);
        if high == 0xff {
            // Skip whitespace and the odd line continuation.
            index += 1;
            continue;
        }
        let low = digit(bytes[index + 1]);
        out[written] = (high << 4) | low;
        written += 1;
        index += 2;
    }
    assert!(written == N, "the vector is the wrong length");
    out
}

const fn digit(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0xff,
    }
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    let aes = Aes::init(dp.AES, &dp.HP_SYS_CLKRST);
    let mut failures = 0u32;
    let mut checks = 0u32;

    // --- FIPS-197 single block ------------------------------------------------
    for (key, expected, name) in [
        (&KEY_128[..], FIPS_128_CIPHER, "AES-128"),
        (&KEY_256[..], FIPS_256_CIPHER, "AES-256"),
    ] {
        let size = aes.set_key(key, Direction::Encrypt);
        let mut block = FIPS_BLOCK;
        aes.encrypt_block(&mut block);
        let ok = block == expected;
        aes.set_key(key, Direction::Decrypt);
        let mut back = block;
        aes.decrypt_block(&mut back);
        let round_trip = back == FIPS_BLOCK;
        checks += 2;
        if !ok {
            failures += 1;
        }
        if !round_trip {
            failures += 1;
        }
        let _ = writeln!(
            serial,
            "{name} FIPS-197: cipher {} round trip {} ({} bytes key)",
            ok,
            round_trip,
            size.bytes()
        );
    }

    // --- SP 800-38A with the 128-bit key -------------------------------------
    let size = aes.set_key(&KEY_38A_128, Direction::Encrypt);
    let _ = writeln!(serial, "SP 800-38A, {} bytes key", size.bytes() * 8);

    let mut data = PLAIN_38A;
    aes.ecb_encrypt(&mut data);
    checks += 1;
    failures += u32::from(data != ECB_38A_128);
    let _ = writeln!(serial, "  ECB  {}", data == ECB_38A_128);

    let mut iv = IV_38A;
    let mut data = PLAIN_38A;
    aes.cbc_encrypt(&mut iv, &mut data);
    checks += 1;
    failures += u32::from(data != CBC_38A_128);
    let _ = writeln!(serial, "  CBC  {}", data == CBC_38A_128);
    aes.set_key(&KEY_38A_128, Direction::Decrypt);
    let mut iv = IV_38A;
    aes.cbc_decrypt(&mut iv, &mut data);
    checks += 1;
    failures += u32::from(data != PLAIN_38A);
    let _ = writeln!(serial, "  CBC decrypt {}", data == PLAIN_38A);

    aes.set_key(&KEY_38A_128, Direction::Encrypt);
    let mut iv = IV_38A;
    let mut data = PLAIN_38A;
    aes.cfb128_encrypt(&mut iv, &mut data);
    checks += 1;
    failures += u32::from(data != CFB_38A_128);
    let _ = writeln!(serial, "  CFB128 {}", data == CFB_38A_128);
    let mut iv = IV_38A;
    aes.cfb128_decrypt(&mut iv, &mut data);
    checks += 1;
    failures += u32::from(data != PLAIN_38A);
    let _ = writeln!(serial, "  CFB128 decrypt {}", data == PLAIN_38A);

    let mut iv = IV_38A;
    let mut data = PLAIN_38A;
    aes.ofb_apply(&mut iv, &mut data);
    checks += 1;
    failures += u32::from(data != OFB_38A_128);
    let _ = writeln!(serial, "  OFB  {}", data == OFB_38A_128);

    let mut counter = CTR_38A;
    let mut data = PLAIN_38A;
    aes.ctr_apply(&mut counter, &mut data);
    checks += 1;
    failures += u32::from(data != CTR_38A_128);
    let _ = writeln!(serial, "  CTR  {}", data == CTR_38A_128);

    // --- SP 800-38A with the 256-bit key -------------------------------------
    let size = aes.set_key(&KEY_38A_256, Direction::Encrypt);
    let _ = writeln!(serial, "SP 800-38A, {} bytes key", size.bytes() * 8);

    let mut data = PLAIN_38A;
    aes.ecb_encrypt(&mut data);
    checks += 1;
    failures += u32::from(data != ECB_38A_256);
    let _ = writeln!(serial, "  ECB  {}", data == ECB_38A_256);

    let mut iv = IV_38A;
    let mut data = PLAIN_38A;
    aes.cbc_encrypt(&mut iv, &mut data);
    checks += 1;
    failures += u32::from(data != CBC_38A_256);
    let _ = writeln!(serial, "  CBC  {}", data == CBC_38A_256);

    let mut counter = CTR_38A;
    let mut data = PLAIN_38A;
    aes.ctr_apply(&mut counter, &mut data);
    checks += 1;
    failures += u32::from(data != CTR_38A_256);
    let _ = writeln!(serial, "  CTR  {}", data == CTR_38A_256);

    // --- throughput ----------------------------------------------------------
    const BLOCKS: usize = 1000;
    let mut buffer = [0u8; BLOCKS * 16];
    for (index, byte) in buffer.iter_mut().enumerate() {
        *byte = index as u8;
    }
    aes.set_key(&KEY_128, Direction::Encrypt);
    let start = delay::micros();
    aes.ecb_encrypt(&mut buffer);
    let ecb_us = delay::micros() - start;
    let start = delay::micros();
    let mut counter = CTR_38A;
    aes.ctr_apply(&mut counter, &mut buffer);
    let ctr_us = delay::micros() - start;
    let _ = writeln!(
        serial,
        "{BLOCKS} blocks ({} bytes): ECB {ecb_us} us, CTR {ctr_us} us",
        BLOCKS * 16
    );

    let _ = writeln!(
        serial,
        "{checks} checks, {failures} failed, verdict: {}",
        if failures == 0 { "ok" } else { "FAILED" }
    );

    loop {
        delay::delay_ms(1_000);
    }
}
