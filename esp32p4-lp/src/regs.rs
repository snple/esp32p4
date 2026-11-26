//! Raw register blocks used by the LP-side runtime.
//!
//! The LP image is a separate binary: for the bundled demos this crate's build
//! script compiles it on its own, without linking `esp32p4-pac`. The handful of
//! registers the LP side touches are therefore written out here from the TRM,
//! with the offset of every block spelled out. The HP side reuses the same
//! definitions for the LP mailbox, which the vendor SVD does not describe.
//!
//! Everything else on the HP side goes through the PAC; this module is not a
//! replacement for it.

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
// LP GPIO (TRM 10.5): a 16-bit port with the same register shape as the HP one.
// ============================================================================

/// Base address of the LP GPIO block.
pub const LP_GPIO_BASE: usize = 0x5012_a000;
/// Number of LP GPIO pins.
pub const LP_GPIO_COUNT: usize = 16;

/// `LP_GPIO_FUNCn_OUT_SEL` value that routes the output register to the pad.
pub const LP_GPIO_OUT_SEL_GPIO: u32 = 32;

/// The LP GPIO register file.
#[repr(C)]
pub struct LpGpioBlock {
    /// `LP_GPIO_CLK_EN` at `0x00`; bit 0 gates the block.
    pub clk_en: VolatileU32,
    /// `LP_GPIO_VER_DATE` at `0x04`.
    pub ver_date: VolatileU32,
    /// `LP_GPIO_OUT_REG` at `0x08`.
    pub out: VolatileU32,
    /// `LP_GPIO_OUT_W1TS_REG` at `0x0c`.
    pub out_w1ts: VolatileU32,
    /// `LP_GPIO_OUT_W1TC_REG` at `0x10`.
    pub out_w1tc: VolatileU32,
    /// `LP_GPIO_ENABLE_REG` at `0x14`.
    pub enable: VolatileU32,
    /// `LP_GPIO_ENABLE_W1TS_REG` at `0x18`.
    pub enable_w1ts: VolatileU32,
    /// `LP_GPIO_ENABLE_W1TC_REG` at `0x1c`.
    pub enable_w1tc: VolatileU32,
    /// `LP_GPIO_STATUS_REG` at `0x20`.
    pub status: VolatileU32,
    /// `LP_GPIO_STATUS_W1TS_REG` at `0x24`.
    pub status_w1ts: VolatileU32,
    /// `LP_GPIO_STATUS_W1TC_REG` at `0x28`.
    pub status_w1tc: VolatileU32,
    /// `LP_GPIO_STATUS_NEXT_REG` at `0x2c`.
    pub status_next: VolatileU32,
    /// `LP_GPIO_IN_REG` at `0x30`.
    pub input: VolatileU32,
    /// `LP_GPIO_PIN0..15` at `0x34..0x70`.
    pub pin: [VolatileU32; LP_GPIO_COUNT],
    /// Unused space up to the output-select array at `0xf4`.
    _reserved: [VolatileU32; 32],
    /// `LP_GPIO_FUNC0..15_OUT_SEL_CFG` at `0xf4..0x130`.
    pub func_out_sel: [VolatileU32; LP_GPIO_COUNT],
}

/// The LP GPIO register file.
#[inline(always)]
pub fn lp_gpio() -> &'static LpGpioBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_GPIO_BASE as *const LpGpioBlock) }
}

// ============================================================================
// LP IO MUX (TRM 10.6): one configuration word per LP pad.
// ============================================================================

/// Base address of the LP IO MUX block.
pub const LP_IO_MUX_BASE: usize = 0x5012_b000;

/// `LP_IOMUX_PADn_DRV` shift, 2 bits: drive strength.
pub const LP_PAD_DRV_SHIFT: u32 = 0;
/// `LP_IOMUX_PADn_RDE`: pull-down enable.
pub const LP_PAD_RDE: u32 = 1 << 2;
/// `LP_IOMUX_PADn_RUE`: pull-up enable.
pub const LP_PAD_RUE: u32 = 1 << 3;
/// `LP_IOMUX_PADn_MUX_SEL`: 1 selects the LP GPIO matrix, 0 the digital GPIO.
pub const LP_PAD_MUX_SEL: u32 = 1 << 4;
/// `LP_IOMUX_PADn_FUN_SEL`, 2 bits at bit 5.
pub const LP_PAD_FUN_SEL_SHIFT: u32 = 5;
/// `LP_IOMUX_PADn_SLP_SEL`: apply the sleep settings while asleep.
pub const LP_PAD_SLP_SEL: u32 = 1 << 7;
/// `LP_IOMUX_PADn_FUN_IE`: input enable in work mode.
pub const LP_PAD_FUN_IE: u32 = 1 << 10;

/// The LP IO MUX register file.
#[repr(C)]
pub struct LpIoMuxBlock {
    /// `LP_IO_MUX_CLK_EN` at `0x00`; bit 0 gates the block.
    pub clk_en: VolatileU32,
    /// `LP_IO_MUX_VER_DATE` at `0x04`.
    pub ver_date: VolatileU32,
    /// `LP_IOMUX_PAD0..15` at `0x08..0x48`.
    pub pad: [VolatileU32; LP_GPIO_COUNT],
}

/// The LP IO MUX register file.
#[inline(always)]
pub fn lp_io_mux() -> &'static LpIoMuxBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_IO_MUX_BASE as *const LpIoMuxBlock) }
}
