//! Exercises the LP temperature sensor from the LP core alone.
//!
//! The image reads the die temperature once, then arms the automatic monitor
//! with a window no reading can satisfy (`low = 0xff`, `high = 0`) and counts
//! the wake interrupts that follow. Widening the window to `0..=0xff`
//! afterwards must stop the count even though sampling keeps running.
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | 0 | raw reading |
//! | 1 | milli-degrees Celsius, as two's complement |
//! | 2 | wake interrupts counted with the tripping window |
//! | 3 | of those, above the high threshold |
//! | 4 | of those, below the low threshold |
//! | 5 | wake count after widening the window |
//! | 6 | raw `LP_TSENS_INT_RAW` at the end |
//! | 7 | `sampling()` while the monitor was armed |
//! | 8 | `LP_TSENS_INT_ENA` read-back |
//! | 9 | `LP_TSENS_CTRL` read-back |

#![no_std]
#![no_main]

use core::sync::atomic::{AtomicU32, Ordering};

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::delay::Delay;
use esp32p4_lp::lp::interrupt::{self, TSENS as TSENS_IRQ};
use esp32p4_lp::lp::tsens::{LpTsens, Range};

/// Triggers to collect before widening the window.
const TARGET_WAKES: u32 = 20;
/// Sample timer period in LP slow-clock cycles; the slow clock runs at about
/// 32 kHz, so 100 cycles is a few milliseconds.
const SAMPLE_RATE: u16 = 100;

static WAKES: AtomicU32 = AtomicU32::new(0);
static ABOVE: AtomicU32 = AtomicU32::new(0);
static BELOW: AtomicU32 = AtomicU32::new(0);

fn on_limit() {
    let sensor = LpTsens::handle();
    if let Some(above) = sensor.monitoring_reason() {
        WAKES.fetch_add(1, Ordering::Relaxed);
        if above {
            ABOVE.fetch_add(1, Ordering::Relaxed);
        } else {
            BELOW.fetch_add(1, Ordering::Relaxed);
        }
    }
    sensor.clear_interrupt();
}

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let mut sensor = LpTsens::init();
    sensor.set_range(Range::Normal);
    shared.set_slot(0, u32::from(sensor.raw()));
    shared.set_slot(1, sensor.millidegrees() as u32);
    shared.set_slot(9, sensor.ctrl_word());
    shared.set_heartbeat(1);

    interrupt::register(TSENS_IRQ, on_limit);
    interrupt::enable(TSENS_IRQ);
    interrupt::enable_global();

    // No raw value can be inside `0xff..=0`, so every sample trips.
    sensor.set_sample_rate(SAMPLE_RATE);
    sensor.set_thresholds(0xff, 0);
    sensor.enable_monitoring(true);
    sensor.enable_interrupt(true);
    sensor.enable_sampling(true);
    shared.set_slot(7, u32::from(sensor.sampling()));
    shared.set_heartbeat(2);

    let mut spins = 0u32;
    while WAKES.load(Ordering::Relaxed) < TARGET_WAKES && spins < 20_000_000 {
        spins += 1;
        core::hint::spin_loop();
    }
    shared.set_slot(2, WAKES.load(Ordering::Relaxed));
    shared.set_slot(3, ABOVE.load(Ordering::Relaxed));
    shared.set_slot(4, BELOW.load(Ordering::Relaxed));

    // Widen the window to the whole range: sampling keeps running, the
    // comparison cannot trip any more.
    sensor.set_thresholds(0, 0xff);
    sensor.clear_interrupt();
    Delay::approximate_40mhz().delay_ms(20);
    shared.set_slot(5, WAKES.load(Ordering::Relaxed));
    shared.set_slot(8, sensor.int_ena_word());
    shared.set_slot(6, sensor.raw_interrupts());
    sensor.enable_sampling(false);
    sensor.enable_monitoring(false);
    sensor.enable_interrupt(false);
    interrupt::disable(TSENS_IRQ);
    shared.set_heartbeat(3);

    shared.set_result(1);

    loop {
        core::hint::spin_loop();
    }
}
