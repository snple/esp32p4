//! Measures two touch channels and leaves the numbers in the shared window.
//!
//! The HP side leaves GPIO10 and GPIO11 floating; this image turns them into
//! touch channels 9 and 10, seeds the baseline with three one-shot
//! measurements, sets each channel's threshold to 5 % of that baseline, and
//! then lets the Touch FSM scan continuously on its own timer.
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | 0 | `LP_TOUCH_DATE` |
//! | 1 | channel mask |
//! | `2 + i` | baseline (`Benchmark`) of channel `i` |
//! | `4 + i` | threshold of channel `i` |
//! | 6 | scans the FSM completed |
//! | 7 | channels the hardware currently calls touched |
//! | 8 | presses seen (rising edges of the above) |
//! | `9 + i` | last `Smooth` reading of channel `i` |
//! | `11 + i` | largest rise above the baseline of channel `i` |
//! | `13 + i` | smallest reading seen on channel `i` |
//! | 15 | reading with the pad, from the self-check |
//! | 16 | reading with the 4-step internal capacitor instead of the pad |
//!
//! A press is whatever the hardware's own threshold logic decides, so the
//! press count is not a software echo of the reading: it is the block's
//! `PAD_ACTIVE` bit.

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::touch::{Config, Data, Touch};

/// Channel under test: channel `n` is GPIO `n + 1`, so channel 5 is GPIO6.
///
/// GPIO6 is the pin that is both free of on-board loads and brought out to the
/// header. GPIO2 carries the LED and GPIO3 the button; GPIO4 and GPIO5 are
/// wired to each other on this board; GPIO10 is not on the header at all, and
/// GPIO11 measures as a saturated count whose measurement never finishes
/// (`CHN_STATUS.SCAN_CURR` parks on it), which blocks the FSM.
const CHANNELS: [u8; 1] = [5];
/// The threshold as a fraction of the measured baseline: ESP-IDF's examples
/// use 5 %.
const THRESHOLD_PERCENT: u32 = 5;
/// Scans spent seeding the baseline before the threshold is fixed.
const SEED_SCANS: u32 = 3;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let mut touch = Touch::init(Config::default());
    let mask = CHANNELS
        .iter()
        .fold(0u16, |acc, channel| acc | 1 << channel);
    touch.enable(mask);
    shared.set_slot(0, touch.version());
    shared.set_slot(1, u32::from(mask));

    // Seed the baseline: the filter needs a few measurements before the
    // stored Benchmark is meaningful.
    for _ in 0..SEED_SCANS {
        for channel in CHANNELS {
            touch.measure(channel);
        }
    }

    let mut baseline = [0u16; CHANNELS.len()];
    for (index, channel) in CHANNELS.iter().enumerate() {
        baseline[index] = touch.read(*channel, Data::Benchmark);
        let threshold = (u32::from(baseline[index]) * THRESHOLD_PERCENT / 100).max(1) as u16;
        touch.set_threshold(*channel, threshold);
        shared.set_slot(2 + index, u32::from(baseline[index]));
        shared.set_slot(4 + index, u32::from(threshold));
    }
    // Sanity check that the analogue path responds at all: swap the pad for the
    // on-die capacitor and watch the reading move. A finger cannot be simulated
    // this way (ENG_CAL disconnects the pad), but a reading that does not budge
    // with the capacitor would mean the front-end is not running.
    let pad_reading = touch.measure(CHANNELS[0]);
    touch.set_internal_capacitor(Some(4));
    let internal_reading = touch.measure(CHANNELS[0]);
    touch.set_internal_capacitor(None);
    shared.set_slot(15, u32::from(pad_reading));
    shared.set_slot(16, u32::from(internal_reading));

    // The benchmark is seeded from measurements taken with the old thresholds,
    // so give the decision logic a clean slate too.
    touch.clear_active();

    touch.start();
    shared.set_heartbeat(1);

    let mut scans = 0u32;
    let mut presses = 0u32;
    let mut previous = 0u16;
    let mut highest = [0u16; CHANNELS.len()];
    let mut lowest = [u16::MAX; CHANNELS.len()];

    loop {
        if touch.interrupts() & 0x1 != 0 {
            // `SCAN_DONE`: one pass over the enabled channels.
            touch.clear_interrupts();
            scans += 1;

            let active = touch.active() & mask;
            if active != 0 && previous == 0 {
                presses += 1;
            }
            previous = active;

            for (index, channel) in CHANNELS.iter().enumerate() {
                let smooth = touch.read(*channel, Data::Smooth);
                let rise = smooth.saturating_sub(baseline[index]);
                highest[index] = highest[index].max(rise);
                lowest[index] = lowest[index].min(smooth);
                shared.set_slot(9 + index, u32::from(smooth));
                shared.set_slot(11 + index, u32::from(highest[index]));
                shared.set_slot(13 + index, u32::from(lowest[index]));
            }

            shared.set_slot(6, scans);
            shared.set_slot(7, u32::from(active));
            shared.set_slot(8, presses);
        }
    }
}
