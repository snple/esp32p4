//! Receives TDM frames on the LP I2S from the HP side.
//!
//! The HP image drives BCK/WS/SD with a pattern that survives any packing the
//! block might apply: the left channel alternates `0xaaaa` / `0x5555` and the
//! right channel is its complement. Both values are the same when their bytes
//! are swapped, so a word is correct whether the block keeps or swaps byte
//! order, stores the left sample in the low or the high half, or does both.
//!
//! Both standards are checked, one burst each: the HP side first drives the
//! word-select edge together with the most significant bit (`MsbAligned`), then
//! one bit before it (`Philips`), and this image re-arms in between.
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | 0 | `LP_I2S_DATE` |
//! | 1-5 | words read, halves complementary, alternation kept, first bad word, left in memory — `MsbAligned` |
//! | 6-7 | the first two words of that burst, so the packing is visible in the log |
//! | 8-12 | the same five numbers for the `Philips` burst |
//! | 13-14 | its first two words |
//!
//! The first word is not checked: the receiver starts mid-stream and the shift
//! register is whatever the bus had in it.

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::i2s::{ClockSource, LpI2s, Standard};

/// Pads the HP image drives through the shorted pairs: GPIO4/5, GPIO7/8 and
/// GPIO14/15 carry BCK, WS and SD.
const BCK_PIN: u8 = 5;
const WS_PIN: u8 = 8;
const SD_PIN: u8 = 15;

/// How long to keep collecting, in spins. The HP side sends a few hundred
/// frames in tens of milliseconds.
const SPIN_LIMIT: u32 = 40_000_000;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let mut i2s = LpI2s::slave(BCK_PIN, WS_PIN, SD_PIN, Standard::MsbAligned);
    i2s.set_clock(ClockSource::LpPeri, 2);
    shared.set_slot(0, i2s.version());
    shared.set_heartbeat(1);

    collect(&i2s, shared, 1);
    i2s.stop();
    shared.set_heartbeat(2);

    // Re-arm for the second burst: the receiver keeps its pads, only the
    // word-select timing changes.
    i2s = LpI2s::slave(BCK_PIN, WS_PIN, SD_PIN, Standard::Philips);
    i2s.set_clock(ClockSource::LpPeri, 2);
    collect(&i2s, shared, 8);
    i2s.stop();
    shared.set_heartbeat(3);

    shared.set_result(1);

    loop {
        core::hint::spin_loop();
    }
}

/// Reads one burst out of the block's memory and leaves the counts in `base..`.
///
/// The burst is over when the memory has been empty for a long run of polls; the
/// HP side sends a few hundred frames back to back.
fn collect(i2s: &LpI2s, shared: LpShared, base: usize) {
    i2s.start();

    let mut words = 0u32;
    let mut complementary = 0u32;
    let mut alternated = 0u32;
    let mut first_bad = 0u32;
    let mut expected: u16 = 0xaaaa;
    let mut previous: Option<u16> = None;
    let mut sample = [0u32; 1];

    let mut spins = 0u32;
    let mut empty_polls = 0u32;
    while spins < SPIN_LIMIT && empty_polls < 200_000 {
        spins += 1;
        if i2s.read(&mut sample) == 0 {
            empty_polls += 1;
            continue;
        }
        empty_polls = 0;
        let word = sample[0];
        if words == 0 {
            shared.set_slot(base + 5, word);
        } else if words == 1 {
            shared.set_slot(base + 6, word);
        }

        let low = word as u16;
        let high = (word >> 16) as u16;
        if words > 0 {
            if low == !high {
                complementary += 1;
            } else if first_bad == 0 {
                first_bad = word;
            }
            // Whichever half carries the left channel: both halves alternate
            // between the two pattern values, so any half works.
            let half = if low == expected { low } else { high };
            if half == expected {
                alternated += 1;
            } else if first_bad == 0 {
                first_bad = word;
            }
            if previous == Some(half) && first_bad == 0 {
                // A repeated half means a lost or doubled word.
                first_bad = word;
            }
            previous = Some(half);
            expected = if expected == 0xaaaa { 0x5555 } else { 0xaaaa };
        }
        words += 1;
    }

    shared.set_slot(base, words);
    shared.set_slot(base + 1, complementary);
    shared.set_slot(base + 2, alternated);
    shared.set_slot(base + 3, first_bad);
    shared.set_slot(base + 4, i2s.available());
}
