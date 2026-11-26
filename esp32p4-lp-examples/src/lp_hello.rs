//! Smallest useful LP image: publish, then bump a heartbeat forever.
//!
//! It is a normal binary target of this crate (see `[[bin]]` in `Cargo.toml`);
//! `esp32p4-examples/build.rs` builds it for the LP core while compiling the HP
//! application.

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        shared.set_heartbeat(beat);
        core::hint::spin_loop();
    }
}
