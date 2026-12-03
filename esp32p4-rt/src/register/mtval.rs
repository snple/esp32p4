//! `mtval` register.

use core::arch::asm;

/// Read `mtval`.
#[inline(always)]
pub fn read() -> usize {
    let value;
    unsafe { asm!("csrr {}, mtval", out(reg) value) };
    value
}
