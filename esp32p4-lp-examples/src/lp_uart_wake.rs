//! Toggles LP pad GPIO4 so an HP UART has real edges to count.
//!
//! The board has GPIO4 wired to GPIO3. The HP side makes GPIO3 an ordinary HP
//! input, routes it into `UART0_RXD`, arms `Wakeup::HP_UART0` in a light sleep
//! and releases `arg0` immediately before the request. This image then drives
//! GPIO4 from the LP side, which keeps running while the HP core sleeps.
//!
//! Driving a *different* pad from the one the HP side watches is what makes the
//! edges visible: a pad owned by `LP_PAD_MUX_SEL` no longer reaches the HP GPIO
//! input register, so the UART cannot see the level of a pad the LP matrix owns.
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
/// Bit of pad GPIO4.
const PIN: u32 = 1 << 4;

/// Ticks between edges: about 2 ms at the 136 kHz LP timer.
const TICKS_PER_EDGE: u64 = 280;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let timer = LpTimer::handle();
    while shared.arg0() == 0 {
        core::hint::spin_loop();
    }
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
            (reg as *mut u32).write_volatile(PIN);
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
