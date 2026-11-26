//! Register blocks the vendor SVD does not describe.
//!
//! Everything else the LP side touches comes from `esp32p4-pac`; this module
//! only holds the LP mailbox, which `esp32p4.svd` does not describe at all
//! (neither the HP side nor the LP side can reach it through the PAC).

use core::cell::UnsafeCell;

/// A 32-bit memory-mapped register.
#[repr(transparent)]
pub struct VolatileU32 {
    value: UnsafeCell<u32>,
}

// SAFETY: the cell is a plain word of MMIO memory; all access goes through
// volatile loads and stores.
unsafe impl Send for VolatileU32 {}
unsafe impl Sync for VolatileU32 {}

impl VolatileU32 {
    /// A register with reset value `value`.
    pub const fn new(value: u32) -> Self {
        Self {
            value: UnsafeCell::new(value),
        }
    }

    /// Read the register.
    #[inline(always)]
    pub fn read(&self) -> u32 {
        // SAFETY: `value` is a `u32` in MMIO space.
        unsafe { core::ptr::read_volatile(self.value.get()) }
    }

    /// Write the register.
    #[inline(always)]
    pub fn write(&self, value: u32) {
        // SAFETY: `value` is a `u32` in MMIO space.
        unsafe { core::ptr::write_volatile(self.value.get(), value) }
    }

    /// Read-modify-write.
    #[inline(always)]
    pub fn modify(&self, f: impl FnOnce(u32) -> u32) {
        self.write(f(self.read()));
    }

    /// Set every bit in `mask`.
    #[inline(always)]
    pub fn set(&self, mask: u32) {
        self.modify(|v| v | mask);
    }

    /// Clear every bit in `mask`.
    #[inline(always)]
    pub fn clear(&self, mask: u32) {
        self.modify(|v| v & !mask);
    }
}

// ============================================================================
// LP mailbox (TRM chapter 24): 16 message registers plus one interrupt bank per
// core. Not in the vendor SVD, so the layout lives here.
// ============================================================================

/// Base address of the LP mailbox controller.
pub const LP_MAILBOX_BASE: usize = 0x5011_8000;
/// Number of message registers.
pub const LP_MAILBOX_MESSAGES: usize = 16;

/// The LP mailbox register file.
#[repr(C)]
pub struct MailboxBlock {
    /// `MB_MESSAGE_0..15` at `0x00..0x3c`.
    pub message: [VolatileU32; LP_MAILBOX_MESSAGES],
    /// `MB_LP_INT_RAW` at `0x40`, read-only.
    pub lp_int_raw: VolatileU32,
    /// `MB_LP_INT_ST` at `0x44`, read-only.
    pub lp_int_st: VolatileU32,
    /// `MB_LP_INT_ENA` at `0x48`.
    pub lp_int_ena: VolatileU32,
    /// `MB_LP_INT_CLR` at `0x4c`, write-only.
    pub lp_int_clr: VolatileU32,
    /// `MB_HP_INT_RAW` at `0x50`, read-only.
    pub hp_int_raw: VolatileU32,
    /// `MB_HP_INT_ST` at `0x54`, read-only.
    pub hp_int_st: VolatileU32,
    /// `MB_HP_INT_ENA` at `0x58`.
    pub hp_int_ena: VolatileU32,
    /// `MB_HP_INT_CLR` at `0x5c`, write-only.
    pub hp_int_clr: VolatileU32,
    /// `MB_REG_CLK_EN` at `0x60`; bit 0 gates the block.
    pub reg_clk_en: VolatileU32,
}

/// The LP mailbox register file.
#[inline(always)]
pub fn mailbox() -> &'static MailboxBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_MAILBOX_BASE as *const MailboxBlock) }
}

// ============================================================================
