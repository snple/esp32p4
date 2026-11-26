//! Default panic handler for an LP image.
//!
//! It records `0xdead_0000` as the fault cause and parks, so the HP core sees a
//! `Fault` state instead of a silent hang.

use crate::abi::{LP_SHARED_ADDR, LpShared};

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    // SAFETY: the shared window is always mapped in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_fault(0xdead_0000, 0);
    loop {
        // SAFETY: `wfi` is available in machine mode.
        unsafe { core::arch::asm!("wfi") }
    }
}
