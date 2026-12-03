//! Reading the true random number generator and checking the numbers.
//!
//! [`Rng`] wraps `LP_TRNG`. A random source cannot be "tested" in the sense of
//! an answer to compare against, so this reads a fixed batch and applies the
//! cheap checks that catch the failure modes this hardware actually has:
//!
//! | Check | Catches |
//! |-------|---------|
//! | ones per bit position | a bit stuck at 0 or 1, or a source that is not varying |
//! | counts per top nibble | a uniform-looking word that only varies in a few bits |
//! | adjacent equal pairs | a register that repeats the same word |
//! | `RNG_SAMPLE_CNT` moving | the ring oscillator not running at all |
//!
//! The batch is 4096 words, read through [`Rng::next_u32`] (one microsecond
//! apart, the rate the reference manual allows). For a batch that size the
//! expected count per bit is 2048 with a standard deviation of 32, and per
//! nibble 256 with a deviation of 15.5; the thresholds below are six deviations,
//! which a working source misses with probability ~1e-9.
//!
//! ```text
//! cargo build --release --bin rng
//! ```
//!
//! Measured on the ESP32-P4 v3.2 board:
//!
//! ```text
//! LP_TRNG version 0x250103, sample counter 0xa7 -> 0x06
//! 4096 words, adjacent equal pairs 0
//! ones per bit: min 1969 (bit 11), max 2070 (bit 1), expected 2048 +- 192
//! values per top nibble: min 239, max 284, expected 256 +- 93
//! verdict: ok
//! ```
//!
//! The sample counter is the tell for the one failure that looks like success:
//! with the ring oscillator stopped the register still returns numbers — they
//! are just not random, and the balance checks alone would need many more words
//! to notice.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::rng::Rng;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Words per batch. Six standard deviations for a batch this size is 192 ones
/// per bit position and 93 words per nibble.
const WORDS: usize = 4096;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    let mut rng = Rng::init(dp.LP_TRNG);
    let version = rng.version();
    let before = rng.sample_count();

    let mut ones = [0u32; 32];
    let mut nibbles = [0u32; 16];
    let mut repeats = 0u32;
    let mut previous: Option<u32> = None;

    for _ in 0..WORDS {
        let value = rng.next_u32();
        ones.iter_mut()
            .enumerate()
            .for_each(|(bit, count)| *count += (value >> bit) & 1);
        nibbles[(value >> 28) as usize] += 1;
        if previous == Some(value) {
            repeats += 1;
        }
        previous = Some(value);
    }

    let after = rng.sample_count();
    let _ = writeln!(
        serial,
        "LP_TRNG version {version:#08x}, sample counter {before:#04x} -> {after:#04x}"
    );
    let _ = writeln!(serial, "{WORDS} words, adjacent equal pairs {repeats}");

    let (min, min_bit) = ones
        .iter()
        .enumerate()
        .fold((u32::MAX, 0), |acc, (bit, &n)| {
            if n < acc.0 { (n, bit as u32) } else { acc }
        });
    let (max, max_bit) = ones
        .iter()
        .enumerate()
        .fold((0, 0), |acc, (bit, &n)| {
            if n > acc.0 { (n, bit as u32) } else { acc }
        });
    let _ = writeln!(
        serial,
        "ones per bit: min {min} (bit {min_bit}), max {max} (bit {max_bit}), expected 2048 +- 192"
    );

    let nibble_min = nibbles.iter().copied().min().unwrap_or(0);
    let nibble_max = nibbles.iter().copied().max().unwrap_or(0);
    let _ = writeln!(
        serial,
        "values per top nibble: min {nibble_min}, max {nibble_max}, expected 256 +- 93"
    );

    // Every check has to hold, and the oscillator has to have produced samples
    // while the batch was read.
    let balance_ok = min >= 2048 - 192 && max <= 2048 + 192;
    let nibble_ok = nibble_min >= 256 - 93 && nibble_max <= 256 + 93;
    let verdict = if balance_ok && nibble_ok && repeats == 0 && after != before {
        "ok"
    } else {
        "FAILED: the source is not producing entropy"
    };
    let _ = writeln!(serial, "verdict: {verdict}");

    // Keep reading, so the numbers can be compared across runs (and so a second
    // attach sees the generator is still alive).
    let mut beat = 0u32;
    loop {
        let _ = writeln!(serial, "beat {beat}: {:#010x}", rng.next_u32());
        beat = beat.wrapping_add(1);
        delay::delay_ms(1_000);
    }
}
