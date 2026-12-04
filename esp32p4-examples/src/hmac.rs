//! HMAC over the SHA accelerator against the RFC 4231 vectors.
//!
//! The HMAC block itself is not used: its key can only come from an eFuse key
//! block, and nothing has been burned into this board's fuses. What runs here is
//! the same construction done with two SHA passes, which is what an application
//! needs today and the reference an HMAC block would be checked against.
//!
//! | What | Covers |
//! |------|--------|
//! | RFC 4231 cases 1-7, all five hashes | the construction, both block sizes |
//! | cases 6 and 7 | keys longer than a block, hashed first |
//! | case 2 fed in 1-, 3- and 7-byte pieces | `update`'s buffering |
//!
//! The expected values are the ones printed in RFC 4231, reproduced with the
//! host's `hmac` module.
//!
//! ```text
//! cargo run --release --bin hmac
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
use esp32p4_hal::hmac::Hmac;
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::sha::{Hash, MAX_DIGEST_BYTES, Sha};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Longest key or message in the vectors below.
const MAX_BYTES: usize = 192;

const ALGOS: [(&str, Hash); 5] = [
    ("SHA-1", Hash::Sha1),
    ("SHA-224", Hash::Sha224),
    ("SHA-256", Hash::Sha256),
    ("SHA-384", Hash::Sha384),
    ("SHA-512", Hash::Sha512),
];

/// One RFC 4231 case: key and message as hex, one expected tag per algorithm.
struct Case {
    name: &'static str,
    key: &'static str,
    data: &'static str,
    expected: [&'static str; 5],
}

const CASES: [Case; 7] = [
    Case {
        name: "1",
        key: "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
        data: "4869205468657265",
        expected: [
            "b617318655057264e28bc0b6fb378c8ef146be00",
            "896fb1128abbdf196832107cd49df33f47b4b1169912ba4f53684b22",
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
            "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6",
            "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854",
        ],
    },
    Case {
        name: "2",
        key: "4a656665",
        data: "7768617420646f2079612077616e7420666f72206e6f7468696e673f",
        expected: [
            "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79",
            "a30e01098bc6dbbf45690f3a7e9e6d0f8bbea2a39e6148008fd05e44",
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            "af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649",
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
        ],
    },
    Case {
        name: "3",
        key: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        data: "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
        expected: [
            "125d7342b9ac11cd91a39af48aa17b4f63f175d3",
            "7fb3cb3588c6c1f6ffa9694d7d6ad2649365b0c1f65d69d1ec8333ea",
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
            "88062608d3e6ad8a0aa2ace014c8a86f0aa635d947ac9febe83ef4e55966144b2a5ab39dc13814b94e3ab6e101a34f27",
            "fa73b0089d56a284efb0f0756c890be9b1b5dbdd8ee81a3655f83e33b2279d39bf3e848279a722c806b485a47e67c807b946a337bee8942674278859e13292fb",
        ],
    },
    Case {
        name: "4",
        key: "0102030405060708090a0b0c0d0e0f10111213141516171819",
        data: "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd",
        expected: [
            "4c9007f4026250c6bc8414f9bf50c86c2d7235da",
            "6c11506874013cac6a2abc1bb382627cec6a90d86efc012de7afec5a",
            "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
            "3e8a69b7783c25851933ab6290af6ca77a9981480850009cc5577c6e1f573b4e6801dd23c4a7d679ccf8a386c674cffb",
            "b0ba465637458c6990e5a8c5f61d4af7e576d97ff94b872de76f8050361ee3dba91ca5c11aa25eb4d679275cc5788063a5f19741120c4f2de2adebeb10a298dd",
        ],
    },
    Case {
        name: "5",
        key: "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
        data: "546573742057697468205472756e636174696f6e",
        expected: [
            "4c1a03424b55e07fe7f27be1d58bb9324a9a5a04",
            "0e2aea68a90c8d37c988bcdb9fca6fa8099cd857c7ec4a1815cac54c",
            "a3b6167473100ee06e0c796c2955552bfa6f7c0a6a8aef8b93f860aab0cd20c5",
            "3abf34c3503b2a23a46efc619baef897f4c8e42c934ce55ccbae9740fcbc1af4ca62269e2a37cd88ba926341efe4aeea",
            "415fad6271580a531d4179bc891d87a650188707922a4fbb36663a1eb16da008711c5b50ddd0fc235084eb9d3364a1454fb2ef67cd1d29fe6773068ea266e96b",
        ],
    },
    Case {
        name: "6",
        key: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        data: "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b6579202d2048617368204b6579204669727374",
        expected: [
            "90d0dace1c1bdc957339307803160335bde6df2b",
            "95e9a0db962095adaebe9b2d6f0dbce2d499f112f2d2b7273fa6870e",
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
            "4ece084485813e9088d2c63a041bc5b44f9ef1012a2b588f3cd11f05033ac4c60c2ef6ab4030fe8296248df163f44952",
            "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598",
        ],
    },
    Case {
        name: "7",
        key: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        data: "5468697320697320612074657374207573696e672061206c6172676572207468616e20626c6f636b2d73697a65206b657920616e642061206c6172676572207468616e20626c6f636b2d73697a6520646174612e20546865206b6579206e6565647320746f20626520686173686564206265666f7265206265696e6720757365642062792074686520484d414320616c676f726974686d2e",
        expected: [
            "217e44bb08b6e06a2d6c30f3cb9f537f97c63356",
            "3a854166ac5d9f023f54d517d0b39dbd946770db9c2b95c9f6f565d1",
            "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
            "6617178e941f020d351e2f254e8fd32c602420feb0b8fb9adccebb82461e99c5a678cc31e799176d3860e6110c46523e",
            "e37b6a775dc87dbaa4dfa9f96e5e3ffddebd71f8867289865df5a32d20cdc944b6022cac3c4982b10d5eeb55c3e4de15134676fb6de0446065c97440fa8c6a58",
        ],
    },
];

/// Parses hex into `out`, returning the number of bytes written.
fn bytes(hex: &str, out: &mut [u8]) -> usize {
    let mut written = 0;
    let mut high: Option<u8> = None;
    for byte in hex.bytes() {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            other => panic!("not a hex digit: {}", other as char),
        };
        match high.take() {
            Some(top) => {
                out[written] = (top << 4) | digit;
                written += 1;
            }
            None => high = Some(digit),
        }
    }
    written
}

/// Formats a digest as lowercase hex.
fn hex<'a>(digest: &[u8], out: &'a mut [u8]) -> &'a str {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for (index, byte) in digest.iter().enumerate() {
        out[index * 2] = DIGITS[(byte >> 4) as usize];
        out[index * 2 + 1] = DIGITS[(byte & 0xf) as usize];
    }
    core::str::from_utf8(&out[..digest.len() * 2]).unwrap_or("?")
}

/// One HMAC, as hex text and its length.
fn tag(sha: &Sha, hash: Hash, key: &[u8], data: &[u8]) -> ([u8; 128], usize) {
    let mut digest = [0u8; MAX_DIGEST_BYTES];
    let mut hmac = Hmac::new(sha, hash, key);
    hmac.update(data);
    let len = hmac.finish(&mut digest).len();

    // 64 bytes of digest print as 128 hex characters.
    let mut text = [0u8; 128];
    let hex_len = hex(&digest[..len], &mut text).len();
    (text, hex_len)
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let sha = Sha::init(dp.SHA, &dp.HP_SYS_CLKRST);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let _machine_timer = MachineTimer::init(clocks.cpu_hz());

    let _ = writeln!(
        serial,
        "\r\nHMAC over the SHA accelerator, CPU {} MHz, RFC 4231\r\n",
        clocks.cpu_hz() / 1_000_000
    );

    let mut key = [0u8; MAX_BYTES];
    let mut data = [0u8; MAX_BYTES];
    let mut total = 0u32;

    for (name, hash) in ALGOS {
        let mut passes = 0u32;
        for case in &CASES {
            let key_len = bytes(case.key, &mut key);
            let data_len = bytes(case.data, &mut data);
            let got = tag(&sha, hash, &key[..key_len], &data[..data_len]);
            let expected = case.expected[match hash {
                Hash::Sha1 => 0,
                Hash::Sha224 => 1,
                Hash::Sha256 => 2,
                Hash::Sha384 => 3,
                _ => 4,
            }];
            if &got.0[..got.1] == expected.as_bytes() {
                passes += 1;
            } else {
                let _ = writeln!(
                    serial,
                    "  {} case {}: {}\r\n",
                    name,
                    case.name,
                    core::str::from_utf8(&got.0[..got.1]).unwrap_or("?")
                );
            }
        }
        total += passes;
        let _ = writeln!(
            serial,
            "{:<8} {} of {} cases\r\n",
            name,
            passes,
            CASES.len()
        );
    }

    // The same message fed in pieces, to exercise the buffering that a one-shot
    // call never touches.
    let case = &CASES[1];
    let key_len = bytes(case.key, &mut key);
    let data_len = bytes(case.data, &mut data);
    let expected = case.expected[2];
    let mut pieces = 0u32;
    for chunk in [1usize, 3, 7] {
        let mut digest = [0u8; MAX_DIGEST_BYTES];
        let mut hmac = Hmac::new(&sha, Hash::Sha256, &key[..key_len]);
        for piece in data[..data_len].chunks(chunk) {
            hmac.update(piece);
        }
        let got = hmac.finish(&mut digest);
        let mut text = [0u8; 128];
        if hex(got, &mut text) == expected {
            pieces += 1;
        }
    }
    total += pieces;
    let _ = writeln!(serial, "pieces   {} of 3\r\n", pieces);

    let _ = writeln!(serial, "total    {} of {}\r\n", total, 5 * 7 + 3);

    loop {
        delay::delay_ms(1_000);
    }
}
