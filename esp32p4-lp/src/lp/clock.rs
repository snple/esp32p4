//! What the LP side is actually clocked at.
//!
//! `LP_PERI_CLK` is the LP fast clock divided by `LP_PERI_DIV_NUM + 1`. The
//! division and the per-peripheral source select live in `LP_AON_CLKRST` and
//! `LP_PERI`; the HP side picks the fast source before it starts the core, so
//! an image only has to read it back.

use esp32p4_pac::{
    LP_AON_CLKRST,
    lp_aon_clkrst::{LpAonclkrstLpClkConf, LpAonclkrstLpClkPoEn},
};

/// Nominal frequency of the XTAL source.
pub const XTAL_HZ: u32 = 40_000_000;
/// Nominal frequency of the LP RC oscillator.
pub const RC_FAST_HZ: u32 = 17_500_000;
/// Frequency of the LP PLL branch.
pub const PLL_LP_HZ: u32 = 8_000_000;
/// Nominal frequency of the LP slow RC oscillator.
pub const RC_SLOW_HZ: u32 = 136_000;
/// Frequency of a 32 kHz crystal, if one is fitted.
pub const XTAL32K_HZ: u32 = 32_768;
/// Nominal frequency of the LP slow RC oscillator's 32 kHz sibling.
pub const RC32K_HZ: u32 = 32_000;

fn aon() -> &'static esp32p4_pac::lp_aon_clkrst::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_AON_CLKRST::PTR }
}

/// The LP fast clock, in Hz.
pub fn fast_hz() -> u32 {
    let conf = &aon().lp_aonclkrst_lp_clk_conf;
    let sel = (conf.read_bits() & LpAonclkrstLpClkConf::LP_AONCLKRST_FAST_CLK_SEL_MASK)
        >> LpAonclkrstLpClkConf::LP_AONCLKRST_FAST_CLK_SEL_OFFSET;
    match sel {
        0 => RC_FAST_HZ,
        1 => XTAL_HZ,
        _ => PLL_LP_HZ,
    }
}

/// The LP slow clock, in Hz: the source of `LP_DYN_SLOW_CLK`, which the RTC
/// timer, the watchdog and the touch sensor's measure interval all count.
///
/// The number is the source's nominal frequency. The real RC oscillator runs
/// some 16 % slow on this board; calibrating it needs the HP side's timer
/// group, so an LP image only gets the nominal value here.
pub fn slow_hz() -> u32 {
    let conf = &aon().lp_aonclkrst_lp_clk_conf;
    let sel = (conf.read_bits() & LpAonclkrstLpClkConf::LP_AONCLKRST_SLOW_CLK_SEL_MASK)
        >> LpAonclkrstLpClkConf::LP_AONCLKRST_SLOW_CLK_SEL_OFFSET;
    match sel {
        0 => RC_SLOW_HZ,
        1 => XTAL32K_HZ,
        _ => RC32K_HZ,
    }
}

/// The LP peripheral clock, in Hz: what the UART and I2C feed their dividers
/// from.
pub fn peri_hz() -> u32 {
    let conf = &aon().lp_aonclkrst_lp_clk_conf;
    let div = (conf.read_bits() & LpAonclkrstLpClkConf::LP_AONCLKRST_LP_PERI_DIV_NUM_MASK)
        >> LpAonclkrstLpClkConf::LP_AONCLKRST_LP_PERI_DIV_NUM_OFFSET;
    fast_hz() / (div + 1)
}

/// Opens every derived-clock output enable the LP peripherals sit behind.
///
/// The bits live in `LP_CLK_PO_EN`, which the HP side does not touch, so an
/// image has to bring `LP_DYN_FAST_CLK` (the source of `LP_PERI_CLK`) and the
/// always-on slow clock up itself.
pub fn enable() {
    let en = &aon().lp_aonclkrst_lp_clk_po_en;
    en.modify_bits(|v| {
        v | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_LP_BUS_OEN
            | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_AON_SLOW_OEN
            | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_AON_FAST_OEN
            | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_SLOW_OEN
            | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_FAST_OEN
    });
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
