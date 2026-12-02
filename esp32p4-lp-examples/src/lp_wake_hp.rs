//! Wakes the HP core out of deep sleep from the LP side.
//!
//! The HP core arms `Wakeup::LP_CORE_WAKEUP`, sends its sleep request and never
//! returns. This image is what brings it back: it waits `arg0` RTC ticks (the
//! HP core sets that before sleeping) and then writes
//! `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP`.
//!
//! What it leaves in the shared window:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | `slot0` | RTC timer when this `main` started, low word |
//! | `slot1` | RTC timer when the trigger was written, low word |
//! | `slot2` | ticks the image actually waited |
//! | `slot3` | `PMU_HP_LP_CPU_COMM` read back right after the trigger |

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::pmu;
use esp32p4_lp::lp::timer::LpTimer;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let timer = LpTimer::handle();
    let start = timer.now();
    shared.set_slot(0, start as u32);

    // `arg0` is zero until the HP core is about to send its request: a poke
    // that lands before the request clears the wake-up status would be lost.
    while shared.arg0() == 0 {
        core::hint::spin_loop();
    }
    let ticks = shared.arg0() as u64;
    while timer.now().wrapping_sub(start) < ticks {
        core::hint::spin_loop();
    }

    let fired = timer.now();
    pmu::trigger_hp();
    shared.set_slot(1, fired as u32);
    shared.set_slot(2, fired.wrapping_sub(start) as u32);
    shared.set_slot(3, pmu::hp_lp_cpu_comm());

    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        shared.set_heartbeat(beat);
        core::hint::spin_loop();
    }
}
