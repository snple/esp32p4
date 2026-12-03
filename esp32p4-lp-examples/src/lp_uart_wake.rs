//! Toggles an LP pad so a UART has real edges to count while the HP core sleeps.
//!
//! The HP side makes one pad an LP output (`lp_gpio::arm_wakeup_output`), arms a
//! UART wake source, starts this image and only then releases `arg0`. The HP core
//! is asleep by the time the edges start, and the LP core keeps running through
//! both a light sleep and a deep sleep.
//!
//! For an **HP** UART the driven pad has to be shorted to a *different* pad that
//! the HP side watches, because a pad owned by `LP_PAD_MUX_SEL` no longer reaches
//! the HP GPIO input register. The LP UART's RXD has no such problem: it is an LP
//! peripheral reading an LP pad (GPIO15, its direct function).
//!
//! The pad is not fixed: `arg1` carries a one-hot mask of the LP GPIO bit to
//! toggle, so the same image serves both a pad shorted to an HP UART input and
//! one shorted to the LP UART's own RXD.
//!
//! | Slot | Meaning |
//! |------|---------|
//! | `slot0` | RTC timer when the first edge went out |
//! | `slot1` | RTC timer of the latest edge |
//! | `slot2` | edges driven so far |

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::timer::LpTimer;

/// `LP_GPIO` at `0x5012_a000`: `OUT_W1TS` at `0x0c`, `OUT_W1TC` at `0x10`.
const LP_GPIO_OUT_W1TC: usize = 0x5012_a010;
const LP_GPIO_OUT_W1TS: usize = 0x5012_a00c;
/// Ticks between edges: about 2 ms at the 136 kHz LP timer.
const TICKS_PER_EDGE: u64 = 280;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let timer = LpTimer::handle();
    while shared.arg0() == 0 || shared.arg1() == 0 {
        core::hint::spin_loop();
    }
    let pin = shared.arg1();
    shared.set_slot(0, timer.now() as u32);

    let mut edges = 0u32;
    loop {
        // SAFETY: a fixed register in the always-on block; the HP core configured
        // this pad as an LP output before starting the image.
        unsafe {
            let reg = if edges & 1 == 0 {
                LP_GPIO_OUT_W1TS
            } else {
                LP_GPIO_OUT_W1TC
            };
            (reg as *mut u32).write_volatile(pin);
        }
        edges = edges.wrapping_add(1);
        shared.set_slot(2, edges);
        shared.set_slot(1, timer.now() as u32);
        shared.set_heartbeat(edges);

        let start = timer.now();
        while timer.now().wrapping_sub(start) < TICKS_PER_EDGE {
            core::hint::spin_loop();
        }
    }
}
