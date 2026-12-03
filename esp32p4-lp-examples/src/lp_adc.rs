//! Exercises the LP ADC from the LP core alone.
//!
//! The ADC channels are HP pads, so the HP side drives them before starting
//! this image and toggles one of them later:
//!
//! - ADC1 channel 0 (GPIO16) low, channel 1 (GPIO17) high, channel 2 (GPIO18)
//!   low;
//! - ADC2 channel 0 (GPIO49) high, channel 1 (GPIO50) low.
//!
//! Once the one-shots are done the image arms the threshold monitor on GPIO16
//! and raises the `armed` slot; the HP side then toggles that pad until the
//! image finishes.
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | 0 | one-shot raw, ADC1 ch0, pad driven low |
//! | 1 | one-shot raw, ADC1 ch1, pad driven high |
//! | 2 | one-shot raw, ADC1 ch2, pad driven low |
//! | 3 | one-shot raw, ADC2 ch0, pad driven high |
//! | 4 | one-shot raw, ADC2 ch1, pad driven low |
//! | 5 | last conversion the monitor took |
//! | 6 | wake interrupts counted while the monitor was armed |
//! | 7 | of those, triggers above the high threshold |
//! | 8 | of those, triggers below the low threshold |
//! | 9 | wake count when the monitor was disarmed |
//! | 10 | `1` once the monitor is armed (the HP side waits for this) |
//! | 11 | wake count after a further delay with the monitor off |
//! | 12 | `LPADC_CLK` in Hz, from the clock tree |
//! | 13 | raw LP ADC interrupt word at the end |

#![no_std]
#![no_main]

use core::sync::atomic::{AtomicU32, Ordering};

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::adc::{Attenuation, LpAdc, Monitor, Trigger, Unit};
use esp32p4_lp::lp::delay::Delay;
use esp32p4_lp::lp::interrupt::{self, ADC as ADC_IRQ};

/// Monitor channel: ADC1 channel 0 is GPIO16, the pad the HP side toggles.
const CHANNEL_UNIT: Unit = Unit::Adc1;
const CHANNEL: u8 = 0;
/// Window the monitor watches. The HP side drives the pad to either rail.
const THRESHOLD_LOW: u16 = 500;
const THRESHOLD_HIGH: u16 = 2_500;
/// Samples per second the monitor takes.
const MONITOR_RATE_HZ: u32 = 2_000;
/// Triggers to collect before disarming; the HP side toggles at about 1 kHz,
/// so this is roughly 50 ms.
const TARGET_WAKES: u32 = 100;

static WAKES: AtomicU32 = AtomicU32::new(0);
static ABOVE: AtomicU32 = AtomicU32::new(0);
static BELOW: AtomicU32 = AtomicU32::new(0);

fn on_threshold() {
    if let Some(trigger) = LpAdc::handle().monitor_trigger(CHANNEL_UNIT) {
        WAKES.fetch_add(1, Ordering::Relaxed);
        match trigger {
            Trigger::High => ABOVE.fetch_add(1, Ordering::Relaxed),
            Trigger::Low => BELOW.fetch_add(1, Ordering::Relaxed),
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let adc = LpAdc::init();
    shared.set_slot(12, adc.clock_hz());

    shared.set_slot(
        0,
        u32::from(adc.read_raw(Unit::Adc1, 0, Attenuation::_12dB)),
    );
    shared.set_slot(
        1,
        u32::from(adc.read_raw(Unit::Adc1, 1, Attenuation::_12dB)),
    );
    shared.set_slot(
        2,
        u32::from(adc.read_raw(Unit::Adc1, 2, Attenuation::_12dB)),
    );
    shared.set_slot(
        3,
        u32::from(adc.read_raw(Unit::Adc2, 0, Attenuation::_12dB)),
    );
    shared.set_slot(
        4,
        u32::from(adc.read_raw(Unit::Adc2, 1, Attenuation::_12dB)),
    );
    shared.set_heartbeat(1);

    interrupt::register(ADC_IRQ, on_threshold);
    interrupt::enable(ADC_IRQ);
    interrupt::enable_global();
    adc.start_monitor(
        CHANNEL_UNIT,
        CHANNEL,
        Attenuation::_12dB,
        Monitor::absolute(THRESHOLD_LOW, THRESHOLD_HIGH).rate_hz(MONITOR_RATE_HZ),
    );
    shared.set_slot(10, 1);
    shared.set_heartbeat(2);

    // The handler runs on its own; wait for enough triggers with a hang guard.
    let mut spins = 0u32;
    while WAKES.load(Ordering::Relaxed) < TARGET_WAKES && spins < 40_000_000 {
        spins += 1;
        core::hint::spin_loop();
    }
    shared.set_slot(6, WAKES.load(Ordering::Relaxed));
    shared.set_slot(7, ABOVE.load(Ordering::Relaxed));
    shared.set_slot(8, BELOW.load(Ordering::Relaxed));
    shared.set_slot(5, u32::from(adc.read_monitor_result(CHANNEL_UNIT)));
    shared.set_heartbeat(3);

    // Disarm, then let the HP side keep toggling: without the monitor the
    // count must not move.
    adc.stop_monitor(CHANNEL_UNIT);
    shared.set_slot(9, WAKES.load(Ordering::Relaxed));
    interrupt::disable(ADC_IRQ);
    Delay::approximate_40mhz().delay_ms(5);
    shared.set_slot(11, WAKES.load(Ordering::Relaxed));
    shared.set_slot(13, adc.raw_interrupts());
    shared.set_heartbeat(4);

    shared.set_result(1);

    loop {
        core::hint::spin_loop();
    }
}
