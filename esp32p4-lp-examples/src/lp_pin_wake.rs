//! Drives an LP pad after a delay, so the HP core's pad wake has a real level
//! change to see.
//!
//! The HP side configures the pad (`esp32p4_hal::lp_gpio::arm_wakeup_output`)
//! and arms a pad wake source on it, then sleeps. This image waits `arg0` RTC
//! ticks and drives the pads in `arg1` high, then holds them there.
//!
//! `arg1` is a one-hot LP GPIO mask, so the same image serves a deep sleep's
//! `EXT_IO` comparator, the LP GPIO block's own edge detector and a light
//! sleep's HP GPIO level detector.
//!
//! | Slot | Meaning |
//! |------|---------|
//! | `slot0` | RTC timer at start |
//! | `slot1` | RTC timer when the pad was driven |
//! | `slot2` | ticks it waited |

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::timer::LpTimer;

/// `LP_GPIO` at `0x5012_a000` + `OUT_W1TS` at `0x0c`.
const LP_GPIO_OUT_W1TS: usize = 0x5012_a00c;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let timer = LpTimer::handle();
    let start = timer.now();
    shared.set_slot(0, start as u32);

    while shared.arg0() == 0 || shared.arg1() == 0 {
        core::hint::spin_loop();
    }
    let ticks = shared.arg0() as u64;
    let pads = shared.arg1();
    while timer.now().wrapping_sub(start) < ticks {
        core::hint::spin_loop();
    }

    // SAFETY: a fixed register in the always-on block; the HP side configured
    // these pads as LP outputs.
    unsafe { (LP_GPIO_OUT_W1TS as *mut u32).write_volatile(pads) };
    let fired = timer.now();
    shared.set_slot(1, fired as u32);
    shared.set_slot(2, fired.wrapping_sub(start) as u32);

    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        shared.set_heartbeat(beat);
        core::hint::spin_loop();
    }
}
