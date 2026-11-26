//! What the LP side is actually clocked at.
//!
//! `LP_PERI_CLK` is the LP fast clock divided by `LP_PERI_DIV_NUM + 1`. The
//! division lives in `LP_AON_CLKRST` and the source selection in both blocks:
//! the HP side picks the source before it starts the core, so an image only
//! has to read it back.

use crate::regs::{
    LP_AON_CLK_AON_FAST_OEN, LP_AON_CLK_AON_SLOW_OEN, LP_AON_CLK_FAST_OEN, LP_AON_CLK_LP_BUS_OEN,
    LP_AON_CLK_SLOW_OEN, LP_AON_FAST_SEL_MASK, LP_AON_FAST_SEL_SHIFT, LP_AON_PERI_DIV_MASK,
    LP_AON_PERI_DIV_SHIFT, lp_aon_clk,
};

/// Opens every derived-clock output enable the LP peripherals sit behind.
///
/// The bits live in `LP_CLK_PO_EN`, which the HP side does not touch, so an
/// image has to bring `LP_DYN_FAST_CLK` (the source of `LP_PERI_CLK`) and the
/// always-on slow clock up itself. Measured on v3.2: without this the UART and
/// I2C registers read and write normally, but nothing moves.
pub fn enable() {
    lp_aon_clk().clk_po_en.set(
        LP_AON_CLK_LP_BUS_OEN
            | LP_AON_CLK_AON_SLOW_OEN
            | LP_AON_CLK_AON_FAST_OEN
            | LP_AON_CLK_SLOW_OEN
            | LP_AON_CLK_FAST_OEN,
    );
}

/// Nominal frequency of the XTAL source.
pub const XTAL_HZ: u32 = 40_000_000;
/// Nominal frequency of the LP RC oscillator.
pub const RC_FAST_HZ: u32 = 17_500_000;
/// Frequency of the LP PLL branch.
pub const PLL_LP_HZ: u32 = 8_000_000;

/// The LP fast clock, in Hz.
pub fn fast_hz() -> u32 {
    let sel = (lp_aon_clk().clk_conf.read() & LP_AON_FAST_SEL_MASK) >> LP_AON_FAST_SEL_SHIFT;
    match sel {
        0 => RC_FAST_HZ,
        1 => XTAL_HZ,
        _ => PLL_LP_HZ,
    }
}

/// The LP peripheral clock, in Hz: what the UART and I2C feed their dividers
/// from.
pub fn peri_hz() -> u32 {
    let div = (lp_aon_clk().clk_conf.read() & LP_AON_PERI_DIV_MASK) >> LP_AON_PERI_DIV_SHIFT;
    fast_hz() / (div + 1)
}

/// Waits roughly `cycles` LP fast-clock cycles.
///
/// Calibrated by measurement, not by a timer: the LP core has no cycle counter
/// the drivers can read while the timer is in use.
#[inline]
pub fn spin(cycles: u32) {
    for _ in 0..cycles {
        core::hint::spin_loop();
    }
}
