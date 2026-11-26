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

/// Number of LP matrix input signals (TRM table 10.13-1); inputs 14..31 are
/// not wired to anything.
pub const LP_GPIO_INPUTS: usize = 14;

/// `LP_GPIO_FUNCn_OUT_SEL` value that routes the output register to the pad.
pub const LP_GPIO_OUT_SEL_GPIO: u32 = 32;

/// Shift of `LP_GPIO_FUNCn_OUT_SEL` in its configuration word.
pub const LP_GPIO_OUT_SEL_SHIFT: u32 = 3;
/// `LP_GPIO_FUNCn_OUT_INV_SEL`.
pub const LP_GPIO_OUT_INV_SEL: u32 = 1 << 2;
/// `LP_GPIO_FUNCn_OE_SEL`: 1 takes the output enable from `LP_GPIO_ENABLE`.
pub const LP_GPIO_OE_SEL: u32 = 1 << 1;
/// `LP_GPIO_FUNCn_OE_INV_SEL`.
pub const LP_GPIO_OE_INV_SEL: u32 = 1;

/// Shift of `LP_GPIO_FUNCn_IN_SEL` in its configuration word.
pub const LP_GPIO_IN_SEL_SHIFT: u32 = 2;
/// `LP_GPIO_FUNCn_IN_INV_SEL`.
pub const LP_GPIO_IN_INV_SEL: u32 = 1;
/// `LP_GPIO_FUNCn_IN_SEL` value that reads a constant 0.
pub const LP_GPIO_IN_SEL_ZERO: u32 = 16;
/// `LP_GPIO_FUNCn_IN_SEL` value that reads a constant 1.
pub const LP_GPIO_IN_SEL_ONE: u32 = 24;

/// `LP_GPIO_PINn_INT_TYPE` shift, three bits: the wake-up/interrupt condition.
pub const LP_PIN_INT_TYPE_SHIFT: u32 = 1;
/// `LP_GPIO_PINn_INT_TYPE` mask.
pub const LP_PIN_INT_TYPE_MASK: u32 = 0b111 << LP_PIN_INT_TYPE_SHIFT;
/// `LP_GPIO_PINn_PAD_DRIVER`: 1 makes the output open-drain.
pub const LP_PIN_PAD_DRIVER: u32 = 1 << 4;

/// Interrupt conditions, as encoded in `LP_GPIO_PINn_INT_TYPE`.
pub const LP_PIN_INT_DISABLE: u32 = 0;
/// Raise on a low-to-high edge.
pub const LP_PIN_INT_RISING: u32 = 1;
/// Raise on a high-to-low edge.
pub const LP_PIN_INT_FALLING: u32 = 2;
/// Raise on either edge.
pub const LP_PIN_INT_ANY_EDGE: u32 = 3;
/// Raise while the pin reads low.
pub const LP_PIN_INT_LOW_LEVEL: u32 = 4;
/// Raise while the pin reads high.
pub const LP_PIN_INT_HIGH_LEVEL: u32 = 5;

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
    /// `LP_GPIO_FUNC0..13_IN_SEL_CFG` at `0x74..0xa8`: one per matrix input.
    pub func_in_sel: [VolatileU32; LP_GPIO_INPUTS],
    /// Unused space up to the output-select array at `0xf4`.
    _reserved: [VolatileU32; 18],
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
/// `LP_IOMUX_PADn_SLP_IE`: input enable while asleep.
pub const LP_PAD_SLP_IE: u32 = 1 << 8;
/// `LP_IOMUX_PADn_SLP_OE`: output enable while asleep.
pub const LP_PAD_SLP_OE: u32 = 1 << 9;
/// `LP_IOMUX_PADn_FUN_IE`: input enable in work mode.
pub const LP_PAD_FUN_IE: u32 = 1 << 10;
/// `LP_IOMUX_PADn_FILTER_EN`: glitch filter on the pad input.
pub const LP_PAD_FILTER_EN: u32 = 1 << 11;

/// The LP IO MUX register file.
#[repr(C)]
pub struct LpIoMuxBlock {
    /// `LP_IO_MUX_CLK_EN` at `0x00`; bit 0 gates the block.
    pub clk_en: VolatileU32,
    /// `LP_IO_MUX_VER_DATE` at `0x04`.
    pub ver_date: VolatileU32,
    /// `LP_IOMUX_PAD0..15` at `0x08..0x48`.
    pub pad: [VolatileU32; LP_GPIO_COUNT],
    /// `LP_IOMUX_EXT_WAKEUP0_SEL` at `0x48`.
    pub ext_wakeup0_sel: VolatileU32,
    /// `LP_IOMUX_LP_PAD_HOLD` at `0x4c`: one hold bit per pad.
    pub hold: VolatileU32,
    /// `LP_IOMUX_LP_PAD_HYS` at `0x50`: one hysteresis bit per pad.
    pub hys: VolatileU32,
}

/// The LP IO MUX register file.
#[inline(always)]
pub fn lp_io_mux() -> &'static LpIoMuxBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_IO_MUX_BASE as *const LpIoMuxBlock) }
}

// ============================================================================
// LP peripheral clock and reset (TRM 21.2.2): one gate and one reset bit per
// LP peripheral. Nothing on the LP side runs until its bit is set.
// ============================================================================

/// Base address of the LP peripheral clock/reset block.
pub const LP_PERI_BASE: usize = 0x5012_0000;

/// `LP_PERI.CLK_EN.CK_EN_LP_INTR`.
pub const LP_CK_EN_LP_INTR: u32 = 1 << 30;
/// `LP_PERI.CLK_EN.CK_EN_LP_UART`.
pub const LP_CK_EN_LP_UART: u32 = 1 << 29;
/// `LP_PERI.CLK_EN.CK_EN_LP_I2C`.
pub const LP_CK_EN_LP_I2C: u32 = 1 << 28;
/// `LP_PERI.CLK_EN.CK_EN_LP_IOMUX`.
pub const LP_CK_EN_LP_IOMUX: u32 = 1 << 20;

/// `LP_PERI.RESET_EN.RST_EN_LP_UART`.
pub const LP_RST_EN_LP_UART: u32 = 1 << 28;
/// `LP_PERI.RESET_EN.RST_EN_LP_I2C`.
pub const LP_RST_EN_LP_I2C: u32 = 1 << 27;

/// The LP peripheral clock/reset block.
#[repr(C)]
pub struct LpPeriBlock {
    /// `LP_PERI_CLK_EN` at `0x00`.
    pub clk_en: VolatileU32,
    /// `LP_PERI_CORE_CLK_SEL` at `0x04`: the per-peripheral source select.
    pub core_clk_sel: VolatileU32,
    /// `LP_PERI_RESET_EN` at `0x08`; write 1 then 0 to pulse a reset.
    pub reset_en: VolatileU32,
}

/// The LP peripheral clock/reset block.
#[inline(always)]
pub fn lp_peri() -> &'static LpPeriBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_PERI_BASE as *const LpPeriBlock) }
}

// ============================================================================
// LP always-on clock and reset (TRM 11): the source and divider behind the
// LP peripheral clock, plus the LP core's reset cause.
// ============================================================================

/// Base address of the LP always-on clock/reset block.
pub const LP_AON_CLKRST_BASE: usize = 0x5011_1000;

/// `LP_AONCLKRST_LP_CLK_CONF.LP_AONCLKRST_FAST_CLK_SEL` shift.
pub const LP_AON_FAST_SEL_SHIFT: u32 = 2;
/// `LP_AONCLKRST_LP_CLK_CONF.LP_AONCLKRST_FAST_CLK_SEL` mask: 0 RC_FAST,
/// 1 XTAL, 2 PLL_LP.
pub const LP_AON_FAST_SEL_MASK: u32 = 0b11 << LP_AON_FAST_SEL_SHIFT;
/// `LP_AONCLKRST_LP_CLK_CONF.LP_AONCLKRST_LP_PERI_DIV_NUM` shift.
pub const LP_AON_PERI_DIV_SHIFT: u32 = 4;
/// `LP_AONCLKRST_LP_CLK_CONF.LP_AONCLKRST_LP_PERI_DIV_NUM` mask.
pub const LP_AON_PERI_DIV_MASK: u32 = 0x3f << LP_AON_PERI_DIV_SHIFT;

/// `LP_AONCLKRST_LP_CLK_PO_EN.CLK_LP_BUS_OEN`: LP bus clock.
pub const LP_AON_CLK_LP_BUS_OEN: u32 = 1 << 1;
/// `LP_AONCLKRST_LP_CLK_PO_EN.CLK_AON_SLOW_OEN`: always-on slow clock, what the
/// LP timer, watchdog and RTC run on.
pub const LP_AON_CLK_AON_SLOW_OEN: u32 = 1 << 2;
/// `LP_AONCLKRST_LP_CLK_PO_EN.CLK_AON_FAST_OEN`: always-on fast clock.
pub const LP_AON_CLK_AON_FAST_OEN: u32 = 1 << 3;
/// `LP_AONCLKRST_LP_CLK_PO_EN.CLK_SLOW_OEN`.
pub const LP_AON_CLK_SLOW_OEN: u32 = 1 << 4;
/// `LP_AONCLKRST_LP_CLK_PO_EN.CLK_FAST_OEN`: `LP_DYN_FAST_CLK`, the source of
/// `LP_PERI_CLK`.
pub const LP_AON_CLK_FAST_OEN: u32 = 1 << 5;

/// `LP_AONCLKRST_LP_RST_EN.RST_EN_LP_TIMER`.
pub const LP_AON_RST_EN_LP_TIMER: u32 = 1 << 27;
/// `LP_AONCLKRST_LP_RST_EN.RST_EN_LP_WDT`.
pub const LP_AON_RST_EN_LP_WDT: u32 = 1 << 26;

/// The LP always-on clock/reset block.
#[repr(C)]
pub struct LpAonClkBlock {
    /// `LP_AONCLKRST_LP_CLK_CONF` at `0x00`.
    pub clk_conf: VolatileU32,
    /// `LP_AONCLKRST_LP_CLK_PO_EN` at `0x04`.
    pub clk_po_en: VolatileU32,
    /// `LP_AONCLKRST_LP_CLK_EN` at `0x08`.
    pub clk_en: VolatileU32,
    /// `LP_AONCLKRST_LP_RST_EN` at `0x0c`.
    pub rst_en: VolatileU32,
    /// `LP_AONCLKRST_RESET_CAUSE` at `0x10`.
    pub reset_cause: VolatileU32,
}

/// The LP always-on clock/reset block.
#[inline(always)]
pub fn lp_aon_clk() -> &'static LpAonClkBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_AON_CLKRST_BASE as *const LpAonClkBlock) }
}

// ============================================================================
// LP interrupt controller (TRM 5.4.1): one status bit per source. The bits are
// not the interrupt ids, which is why the dispatcher keys on this register.
// ============================================================================

/// Base address of the LP interrupt controller.
pub const LP_INTR_BASE: usize = 0x5012_c000;

/// `LP_INTR.STATUS` bit of the LP UART interrupt.
pub const LP_INTR_ST_UART: u32 = 1 << 14;
/// `LP_INTR.STATUS` bit of the LP I2C interrupt.
pub const LP_INTR_ST_I2C: u32 = 1 << 19;
/// `LP_INTR.STATUS` bit of the LP GPIO interrupt.
pub const LP_INTR_ST_GPIO: u32 = 1 << 20;
/// `LP_INTR.STATUS` bit of the LP ADC interrupt.
pub const LP_INTR_ST_ADC: u32 = 1 << 21;
/// `LP_INTR.STATUS` bit of the LP mailbox interrupt.
pub const LP_INTR_ST_MAILBOX: u32 = 1 << 25;
/// `LP_INTR.STATUS` bit of timer 0.
pub const LP_INTR_ST_TIMER: u32 = 1 << 28;
/// `LP_INTR.STATUS` bit of the LP watchdog.
pub const LP_INTR_ST_WDT: u32 = 1 << 29;
/// `LP_INTR.STATUS` bit of the HP core's interrupt.
pub const LP_INTR_ST_HP: u32 = 1 << 31;

/// The LP interrupt controller.
#[repr(C)]
pub struct LpIntrBlock {
    /// `LP_INTR_SW_INT_RAW` at `0x00`.
    pub sw_int_raw: VolatileU32,
    /// `LP_INTR_SW_INT_ST` at `0x04`.
    pub sw_int_st: VolatileU32,
    /// `LP_INTR_SW_INT_ENA` at `0x08`.
    pub sw_int_ena: VolatileU32,
    /// `LP_INTR_SW_INT_CLR` at `0x0c`.
    pub sw_int_clr: VolatileU32,
    /// `LP_INTR_STATUS` at `0x10`, read-only.
    pub status: VolatileU32,
}

/// The LP interrupt controller.
#[inline(always)]
pub fn lp_intr() -> &'static LpIntrBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_INTR_BASE as *const LpIntrBlock) }
}

// ============================================================================
// LP UART (TRM 30): the HP UART's register file minus the SYNC/update layer —
// the LP variant takes effect on write.
// ============================================================================

/// Base address of the LP UART.
pub const LP_UART_BASE: usize = 0x5012_1000;
/// Depth of both LP UART FIFOs, in bytes.
pub const LP_UART_FIFO_DEPTH: u32 = 128;

/// `LP_UART_CLKDIV_SYNC.CLKDIV` mask (integer part).
pub const LP_UART_CLKDIV_MASK: u32 = 0xfff;
/// `LP_UART_CLKDIV_SYNC.CLKDIV_FRAG` shift, in sixteenths.
pub const LP_UART_CLKDIV_FRAG_SHIFT: u32 = 20;
/// `LP_UART_CONF0_SYNC.PARITY`: 0 even, 1 odd.
pub const LP_UART_CONF0_PARITY: u32 = 1 << 0;
/// `LP_UART_CONF0_SYNC.PARITY_EN`.
pub const LP_UART_CONF0_PARITY_EN: u32 = 1 << 1;
/// `LP_UART_CONF0_SYNC.BIT_NUM` shift: 0 = 5 bits ... 3 = 8 bits.
pub const LP_UART_CONF0_BIT_NUM_SHIFT: u32 = 2;
/// `LP_UART_CONF0_SYNC.STOP_BIT_NUM` shift: 1..3 stop bits.
pub const LP_UART_CONF0_STOP_BIT_NUM_SHIFT: u32 = 4;
/// `LP_UART_CONF0_SYNC.LOOPBACK`: the transmitter feeds the receiver.
pub const LP_UART_CONF0_LOOPBACK: u32 = 1 << 12;
/// `LP_UART_CONF0_SYNC.RXFIFO_RST`.
pub const LP_UART_CONF0_RXFIFO_RST: u32 = 1 << 22;
/// `LP_UART_CONF0_SYNC.TXFIFO_RST`.
pub const LP_UART_CONF0_TXFIFO_RST: u32 = 1 << 23;

/// `LP_UART_CONF0_SYNC.MEM_CLK_EN`: clock for the FIFO memories.
pub const LP_UART_CONF0_MEM_CLK_EN: u32 = 1 << 20;

/// `LP_UART_CONF1.CLK_EN`: gate of the register/peripheral clock.
pub const LP_UART_CONF1_CLK_EN: u32 = 1 << 8;

/// `LP_UART_INT_RAW.RXFIFO_FULL`.
pub const LP_UART_INT_RXFIFO_FULL: u32 = 1 << 0;
/// `LP_UART_INT_RAW.TXFIFO_EMPTY`.
pub const LP_UART_INT_TXFIFO_EMPTY: u32 = 1 << 1;

/// Shift of `RXFIFO_CNT` in `LP_UART_STATUS`.
pub const LP_UART_STATUS_RX_CNT_SHIFT: u32 = 3;
/// Shift of `TXFIFO_CNT` in `LP_UART_STATUS`.
pub const LP_UART_STATUS_TX_CNT_SHIFT: u32 = 19;

/// The LP UART register file.
#[repr(C)]
pub struct LpUartBlock {
    /// `LP_UART_FIFO` at `0x00`: write a byte to transmit, read to receive.
    pub fifo: VolatileU32,
    /// `LP_UART_INT_RAW` at `0x04`.
    pub int_raw: VolatileU32,
    /// `LP_UART_INT_ST` at `0x08`.
    pub int_st: VolatileU32,
    /// `LP_UART_INT_ENA` at `0x0c`.
    pub int_ena: VolatileU32,
    /// `LP_UART_INT_CLR` at `0x10`.
    pub int_clr: VolatileU32,
    /// `LP_UART_CLKDIV_SYNC` at `0x14`.
    pub clkdiv: VolatileU32,
    /// `LP_UART_RX_FILT` at `0x18`.
    pub rx_filt: VolatileU32,
    /// `LP_UART_STATUS` at `0x1c`.
    pub status: VolatileU32,
    /// `LP_UART_CONF0_SYNC` at `0x20`.
    pub conf0: VolatileU32,
    /// `LP_UART_CONF1` at `0x24`.
    pub conf1: VolatileU32,
}

/// The LP UART register file.
#[inline(always)]
pub fn lp_uart() -> &'static LpUartBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_UART_BASE as *const LpUartBlock) }
}

// ============================================================================
// LP I2C (TRM 17.5): the HP I2C register file; only the master role is used
// here. Command op codes and timing follow the HP driver.
// ============================================================================

/// Base address of the LP I2C controller.
pub const LP_I2C_BASE: usize = 0x5012_2000;
/// Number of command registers.
pub const LP_I2C_COMMANDS: usize = 8;
/// Depth of both LP I2C FIFOs, in bytes.
pub const LP_I2C_FIFO_DEPTH: u32 = 16;

/// `LP_I2C_CTR.CLK_EN`: gates the controller's own clock; nothing moves
/// without it, and it is separate from `LP_PERI`'s gate.
pub const LP_I2C_CTR_CLK_EN: u32 = 1 << 8;
/// Not `MS_MODE`: the LP I2C block has no slave role, so only the FIFO
/// configuration registers use this layout.
pub const LP_I2C_CTR_CONF_UPGATE: u32 = 1 << 11;

/// `LP_I2C_INT_RAW.NACK`.
pub const LP_I2C_INT_NACK: u32 = 1 << 10;
/// `LP_I2C_INT_RAW.TIME_OUT`.
pub const LP_I2C_INT_TIME_OUT: u32 = 1 << 8;
/// `LP_I2C_INT_RAW.TRANS_COMPLETE`.
pub const LP_I2C_INT_TRANS_COMPLETE: u32 = 1 << 7;
/// `LP_I2C_INT_RAW.ARBITRATION_LOST`.
pub const LP_I2C_INT_ARBITRATION_LOST: u32 = 1 << 5;
/// `LP_I2C_INT_RAW.END_DETECT`.
pub const LP_I2C_INT_END_DETECT: u32 = 1 << 3;
/// `LP_I2C_INT_RAW.RXFIFO_OVF`.
pub const LP_I2C_INT_RX_OVF: u32 = 1 << 2;
/// Every interrupt flag, for a single clear write.
pub const LP_I2C_INT_ALL: u32 = 0x7_ffff;

/// The LP I2C register file.
#[repr(C)]
pub struct LpI2cBlock {
    /// `LP_I2C_SCL_LOW_PERIOD` at `0x00`.
    pub scl_low_period: VolatileU32,
    /// `LP_I2C_CTR` at `0x04`.
    pub ctr: VolatileU32,
    /// `LP_I2C_SR` at `0x08`, read-only.
    pub sr: VolatileU32,
    /// `LP_I2C_TO` at `0x0c`.
    pub to: VolatileU32,
    _reserved0: VolatileU32,
    /// `LP_I2C_FIFO_ST` at `0x14`, read-only.
    pub fifo_st: VolatileU32,
    /// `LP_I2C_FIFO_CONF` at `0x18`.
    pub fifo_conf: VolatileU32,
    /// `LP_I2C_DATA` at `0x1c`: write a byte to transmit, read to receive.
    pub data: VolatileU32,
    /// `LP_I2C_INT_RAW` at `0x20`.
    pub int_raw: VolatileU32,
    /// `LP_I2C_INT_CLR` at `0x24`.
    pub int_clr: VolatileU32,
    /// `LP_I2C_INT_ENA` at `0x28`.
    pub int_ena: VolatileU32,
    /// `LP_I2C_INT_STATUS` at `0x2c`.
    pub int_status: VolatileU32,
    /// `LP_I2C_SDA_HOLD` at `0x30`.
    pub sda_hold: VolatileU32,
    /// `LP_I2C_SDA_SAMPLE` at `0x34`.
    pub sda_sample: VolatileU32,
    /// `LP_I2C_SCL_HIGH_PERIOD` at `0x38`.
    pub scl_high_period: VolatileU32,
    _reserved1: VolatileU32,
    /// `LP_I2C_SCL_START_HOLD` at `0x40`.
    pub scl_start_hold: VolatileU32,
    /// `LP_I2C_SCL_RSTART_SETUP` at `0x44`.
    pub scl_rstart_setup: VolatileU32,
    /// `LP_I2C_SCL_STOP_HOLD` at `0x48`.
    pub scl_stop_hold: VolatileU32,
    /// `LP_I2C_SCL_STOP_SETUP` at `0x4c`.
    pub scl_stop_setup: VolatileU32,
    /// `LP_I2C_FILTER_CFG` at `0x50`.
    pub filter_cfg: VolatileU32,
    /// `LP_I2C_CLK_CONF` at `0x54`.
    pub clk_conf: VolatileU32,
    /// `LP_I2C_COMD0..7` at `0x58..0x74`.
    pub comd: [VolatileU32; LP_I2C_COMMANDS],
}

/// The LP I2C register file.
#[inline(always)]
pub fn lp_i2c() -> &'static LpI2cBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_I2C_BASE as *const LpI2cBlock) }
}

// ============================================================================
// LP timer (TRM 19): a 48-bit RTC counter with two comparators. The SVD omits
// the UPDATE command bit, so it is spelled out here.
// ============================================================================

/// Base address of the LP timer.
pub const LP_TIMER_BASE: usize = 0x5011_2000;

/// `LP_TIMER_UPDATE.MAIN_TIMER_UPDATE`: latch the comparator values.
pub const LP_TIMER_UPDATE_CMD: u32 = 1 << 0;
/// `LP_TIMER_DATE` bit 31: the block's clock gate.
pub const LP_TIMER_CLK_EN: u32 = 1 << 31;
/// `LP_WDT_DATE` bit 31: the block's clock gate.
pub const LP_WDT_CLK_EN: u32 = 1 << 31;

/// `LP_TIMER_INT_RAW.SOC_WAKEUP_INT_RAW`.
pub const LP_TIMER_INT_SOC_WAKEUP: u32 = 1 << 31;
/// `LP_TIMER_INT_RAW.OVERFLOW_RAW`.
pub const LP_TIMER_INT_OVERFLOW: u32 = 1 << 30;
/// `LP_TIMER_LP_INT_RAW.MAIN_TIMER_LP_INT_RAW`: comparator 0 matched.
pub const LP_TIMER_INT_LP: u32 = 1 << 31;
/// `LP_TIMER_LP_INT_RAW.MAIN_TIMER_OVERFLOW_LP_INT_RAW`.
pub const LP_TIMER_INT_LP_OVERFLOW: u32 = 1 << 30;

/// The LP timer register file.
#[repr(C)]
pub struct LpTimerBlock {
    /// Comparator 0 target, low word at `0x00`.
    pub tar0_low: VolatileU32,
    /// Comparator 0 target, high word at `0x04`.
    pub tar0_high: VolatileU32,
    /// Comparator 1 target, low word at `0x08`.
    pub tar1_low: VolatileU32,
    /// Comparator 1 target, high word at `0x0c`.
    pub tar1_high: VolatileU32,
    /// `LP_TIMER_UPDATE` at `0x10`.
    pub update: VolatileU32,
    /// `LP_TIMER_MAIN_BUF0_LOW` at `0x14`, read-only snapshot.
    pub buf0_low: VolatileU32,
    /// `LP_TIMER_MAIN_BUF0_HIGH` at `0x18`.
    pub buf0_high: VolatileU32,
    /// `LP_TIMER_MAIN_BUF1_LOW` at `0x1c`.
    pub buf1_low: VolatileU32,
    /// `LP_TIMER_MAIN_BUF1_HIGH` at `0x20`.
    pub buf1_high: VolatileU32,
    /// `LP_TIMER_MAIN_OVERFLOW` at `0x24`.
    pub main_overflow: VolatileU32,
    /// `LP_TIMER_INT_RAW` at `0x28`.
    pub int_raw: VolatileU32,
    /// `LP_TIMER_INT_ST` at `0x2c`.
    pub int_st: VolatileU32,
    /// `LP_TIMER_INT_ENA` at `0x30`.
    pub int_ena: VolatileU32,
    /// `LP_TIMER_INT_CLR` at `0x34`.
    pub int_clr: VolatileU32,
    /// `LP_TIMER_LP_INT_RAW` at `0x38`.
    pub lp_int_raw: VolatileU32,
    /// `LP_TIMER_LP_INT_ST` at `0x3c`.
    pub lp_int_st: VolatileU32,
    /// `LP_TIMER_LP_INT_ENA` at `0x40`.
    pub lp_int_ena: VolatileU32,
    /// `LP_TIMER_LP_INT_CLR` at `0x44`.
    pub lp_int_clr: VolatileU32,
    _reserved: [VolatileU32; 238],
    /// `LP_TIMER_DATE` at `0x3fc`; bit 31 also gates the block's clock.
    pub date: VolatileU32,
}

/// The LP timer register file.
#[inline(always)]
pub fn lp_timer() -> &'static LpTimerBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_TIMER_BASE as *const LpTimerBlock) }
}

// ============================================================================
// LP watchdog (TRM 19.6): four stages, a key-protected configuration and a
// feed register.
// ============================================================================

/// Base address of the LP watchdog.
pub const LP_WDT_BASE: usize = 0x5011_6000;
/// Key that unlocks `CONFIG0..4` in `WPROTECT`.
pub const LP_WDT_WKEY_UNLOCK: u32 = 0x50d8_3aa1;
/// Key that unlocks `SWD_CONFIG` in `SWD_WPROTECT`.
pub const LP_WDT_SWD_WKEY_UNLOCK: u32 = 0x50d8_3aa1;

/// `LP_WDT_CONFIG0.WDT_EN`.
pub const LP_WDT_EN: u32 = 1 << 31;
/// `LP_WDT_CONFIG0.WDT_STG0` shift; 0 off, 1 interrupt, 2 reset the LP core,
/// 3 reset the system.
pub const LP_WDT_STG0_SHIFT: u32 = 28;
/// `LP_WDT_CONFIG0.WDT_CHIP_RESET_EN`.
pub const LP_WDT_CHIP_RESET_EN: u32 = 1 << 8;
/// `LP_WDT_INT_RAW.LP_WDT_INT_RAW`: stage 0 fired.
pub const LP_WDT_INT_STAGE0: u32 = 1 << 31;
/// `LP_WDT_INT_RAW.SUPER_WDT_INT_RAW`: a later stage fired.
pub const LP_WDT_INT_SUPER: u32 = 1 << 30;

/// The LP watchdog register file.
#[repr(C)]
pub struct LpWdtBlock {
    /// `LP_WDT_CONFIG0` at `0x00`.
    pub config0: VolatileU32,
    /// `LP_WDT_CONFIG1` at `0x04`: stage 0 hold time.
    pub config1: VolatileU32,
    /// `LP_WDT_CONFIG2` at `0x08`: stage 1 hold time.
    pub config2: VolatileU32,
    /// `LP_WDT_CONFIG3` at `0x0c`: stage 2 hold time.
    pub config3: VolatileU32,
    /// `LP_WDT_CONFIG4` at `0x10`: stage 3 hold time.
    pub config4: VolatileU32,
    /// `LP_WDT_FEED` at `0x14`: write anything to reload the counter.
    pub feed: VolatileU32,
    /// `LP_WDT_WPROTECT` at `0x18`.
    pub wprotect: VolatileU32,
    /// `LP_WDT_SWD_CONFIG` at `0x1c`.
    pub swd_config: VolatileU32,
    /// `LP_WDT_SWD_WPROTECT` at `0x20`.
    pub swd_wprotect: VolatileU32,
    /// `LP_WDT_INT_RAW` at `0x24`.
    pub int_raw: VolatileU32,
    /// `LP_WDT_INT_ST` at `0x28`.
    pub int_st: VolatileU32,
    /// `LP_WDT_INT_ENA` at `0x2c`.
    pub int_ena: VolatileU32,
    /// `LP_WDT_INT_CLR` at `0x30`.
    pub int_clr: VolatileU32,
    _reserved: [VolatileU32; 242],
    /// `LP_WDT_DATE` at `0x3fc`; bit 31 also gates the block's clock.
    pub date: VolatileU32,
}

/// The LP watchdog register file.
#[inline(always)]
pub fn lp_wdt() -> &'static LpWdtBlock {
    // SAFETY: a fixed MMIO block; the handle is a ZST view.
    unsafe { &*(LP_WDT_BASE as *const LpWdtBlock) }
}
