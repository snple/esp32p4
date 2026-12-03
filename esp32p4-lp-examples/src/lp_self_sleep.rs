//! Puts the LP core to sleep on its own request, and expects the HP core to
//! wake it again.
//!
//! The image beats a heartbeat for a few rounds, publishes `Sleeping`, and
//! writes `PMU_LP_CPU_PWR1.SLEEP_REQ`. The request is honoured asynchronously:
//! the halt lands a few instructions later, so nothing may be published after
//! it.
//!
//! A wake is a **restart**, not a resume — the core begins again at its entry
//! point, which is why the boot count lives in LP SRAM rather than in a
//! register: `slot4` increments on every entry, so the HP side can tell a
//! restart from a core that never slept.
//!
//! | Slot | Meaning |
//! |------|---------|
//! | `slot0` | RTC timer when this `main` started |
//! | `slot1` | RTC timer at the last heartbeat |
//! | `slot2` | RTC timer when the last sleep was requested |
//! | `slot3` | heartbeats in this run |
//! | `slot4` | how many times `main` has been entered |

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared, LpState};
use esp32p4_lp::lp::{pmu::sleep_lp, timer::LpTimer};

/// Heartbeats before the sleep request, so the HP side sees it running first.
const BEATS_BEFORE_SLEEP: u32 = 40;
/// Ticks between heartbeats: about 5 ms at the 136 kHz LP timer.
const TICKS_PER_BEAT: u64 = 680;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    let timer = LpTimer::handle();
    // Before `publish_running`, so a restart is counted even if the HP side is
    // looking at the state word right now.
    shared.set_slot(4, shared.slot(4).wrapping_add(1));
    shared.publish_running();
    shared.set_slot(0, timer.now() as u32);

    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        shared.set_heartbeat(beat);
        shared.set_slot(3, beat);
        shared.set_slot(1, timer.now() as u32);

        if beat == BEATS_BEFORE_SLEEP {
            shared.set_slot(2, timer.now() as u32);
            shared.set_state(LpState::Sleeping);
            // Stores are posted: let the state write land before the request.
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            for _ in 0..1_000 {
                core::hint::spin_loop();
            }
            sleep_lp();
            // The halt lands a few instructions after the request; the core
            // restarts from `main` on the next wake, so nothing below matters.
            loop {
                core::hint::spin_loop();
            }
        }

        let start = timer.now();
        while timer.now().wrapping_sub(start) < TICKS_PER_BEAT {
            core::hint::spin_loop();
        }
    }
}
