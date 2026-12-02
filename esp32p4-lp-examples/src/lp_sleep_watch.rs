//! Sleep watcher: records what the LP core and the PMU do while the chip sleeps.
//!
//! The HP core starts this image, sends the chip to deep sleep and never comes
//! back through the call it made. This image is what is left to report: LP SRAM
//! is in the always-on domain and survives both the sleep and the reset that
//! ends it, and the PMU sits in the same `0x5011_0000` block, so it stays
//! readable from here.
//!
//! Two signals come out of it. The RTC timer tells whether this core was woken
//! and when: a stall shows up as a gap far longer than one loop iteration, and a
//! requested reset shows up as a new `main` entry. The PMU block tells what the
//! hardware did — and when the state machine stops moving, the whole block is
//! copied into LP SRAM so the HP core can read it after it comes back.
//!
//! What it leaves in the shared window:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | `heartbeat` | loop iterations since this `main` started |
//! | `wake_count` | resumptions after a gap longer than [`WAKE_GAP_TICKS`] |
//! | `slot0`/`slot1` | RTC timer at the last iteration, low and high word |
//! | `slot2` | longest gap seen, in RTC ticks |
//! | `slot3` | how many times `main` has started, across restarts |
//! | `slot4` | RTC timer when this `main` started |
//! | `slot5` | RTC timer when the first long gap ended |
//! | `slot6`/`slot7` | RTC timer when the HP core went under (written by the HP side) |
//! | `slot8`/`slot9` | `PMU_MAIN_STATE`/`PMU_PWR_STATE` at the last sample |
//! | `slot10`/`slot11` | `PMU_LP_INT_RAW`/`PMU_SLP_WAKEUP_STATUS0` at the last sample |
//! | `slot12` | number of PMU block dumps taken |

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::timer::LpTimer;

/// A gap this long means the core was slept rather than merely slowed down.
const WAKE_GAP_TICKS: u64 = 64;

/// The PMU, at `LP_AON_BASE + 0x5000`.
const PMU: usize = 0x5011_5000;
const PMU_MAIN_STATE: usize = PMU + 0x1a4;
const PMU_PWR_STATE: usize = PMU + 0x1a8;
const PMU_LP_INT_RAW: usize = PMU + 0x174;
const PMU_SLP_WAKEUP_STATUS0: usize = PMU + 0x144;

/// `current_st` value of `HP_ACTIVE`, the state the chip runs in.
const ACTIVE: u32 = 4;

/// Where the PMU block is copied to, below the shared window.
const DUMP_FIRST: usize = 0x5010_e000;
const DUMP_LAST: usize = 0x5010_e800;
const DUMP_MAGIC_FIRST: u32 = 0x504d_5531;
const DUMP_MAGIC_LAST: u32 = 0x504d_5532;
const DUMP_WORDS: usize = 0x400 / 4;

/// How often the PMU is sampled, in RTC ticks.
const SAMPLE_TICKS: u64 = 4096;

fn peek(address: usize) -> u32 {
    // SAFETY: the LP core owns these reads and the addresses are fixed registers
    // in the always-on block.
    unsafe { core::ptr::read_volatile(address as *const u32) }
}

/// Copies the PMU's register block into LP SRAM, magic last so a reader can
/// tell a complete copy from a torn one.
fn dump_pmu(base: usize, magic: u32) {
    let mut word = 0;
    while word < DUMP_WORDS {
        let value = peek(PMU + word * 4);
        // SAFETY: `base` points into LP SRAM, above this image and below the
        // shared window.
        unsafe { core::ptr::write_volatile((base + word * 4) as *mut u32, value) };
        word += 1;
    }
    // SAFETY: as above; the magic goes in the word after the copy.
    unsafe { core::ptr::write_volatile((base + 0x400) as *mut u32, magic) };
}

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let timer = LpTimer::handle();
    let start = timer.now();
    // LP SRAM survives everything short of losing the always-on domain, so these
    // tell a resumption apart from a restart.
    shared.set_slot(3, shared.slot(3).wrapping_add(1));
    shared.set_slot(4, start as u32);

    let mut heartbeat = 0u32;
    let mut wakes = 0u32;
    let mut longest = 0u64;
    let mut last = start;
    let mut sampled = start;
    let mut dumps = 0u32;

    loop {
        let now = timer.now();
        let gap = now.wrapping_sub(last);
        if gap > WAKE_GAP_TICKS {
            wakes = wakes.wrapping_add(1);
            shared.set_wake_count(wakes);
            if shared.slot(5) == 0 {
                shared.set_slot(5, now as u32);
            }
        }
        if gap > longest {
            longest = gap;
            shared.set_slot(2, longest as u32);
        }
        last = now;

        if now.wrapping_sub(sampled) >= SAMPLE_TICKS {
            sampled = now;
            let state = peek(PMU_MAIN_STATE);
            shared.set_slot(8, state);
            shared.set_slot(9, peek(PMU_PWR_STATE));
            shared.set_slot(10, peek(PMU_LP_INT_RAW));
            shared.set_slot(11, peek(PMU_SLP_WAKEUP_STATUS0));
            // The first sample taken outside `HP_ACTIVE` shows what the sleep
            // state itself looks like — or, when the machine never gets there,
            // the switching state it is stuck in.
            if (state >> 25) & 0x7f != ACTIVE {
                if dumps == 0 {
                    dump_pmu(DUMP_FIRST, DUMP_MAGIC_FIRST);
                }
                dump_pmu(DUMP_LAST, DUMP_MAGIC_LAST);
                dumps = dumps.wrapping_add(1);
                shared.set_slot(12, dumps);
            }
        }

        heartbeat = heartbeat.wrapping_add(1);
        shared.set_heartbeat(heartbeat);
        shared.set_slot(0, now as u32);
        shared.set_slot(1, (now >> 32) as u32);
    }
}
