//! LP watchdog.
//!
//! Four stages, each with a hold time in LP slow-clock ticks. Stage 0 is
//! configured as an interrupt here, which is what the drivers use to notice a
//! hung loop; later stages would reset the LP core or the whole chip.
//!
//! The configuration registers are key-protected: `WPROTECT` has to hold the
//! unlock key while they are written and the key has to be removed again,
//! otherwise a stray write can silently disarm the watchdog.

use crate::lp::clock;
use crate::regs::{
    LP_AON_RST_EN_LP_WDT, LP_WDT_CLK_EN, LP_WDT_EN, LP_WDT_INT_STAGE0, LP_WDT_STG0_SHIFT,
    LP_WDT_WKEY_UNLOCK, lp_aon_clk, lp_wdt,
};

/// The LP watchdog.
pub struct LpWdt;

impl LpWdt {
    /// Starts the watchdog with stage 0 firing an interrupt after
    /// `stage0_ticks` LP slow-clock ticks.
    pub fn new(stage0_ticks: u32) -> Self {
        clock::enable();
        let rst = &lp_aon_clk().rst_en;
        rst.set(LP_AON_RST_EN_LP_WDT);
        rst.clear(LP_AON_RST_EN_LP_WDT);

        let wdt = lp_wdt();
        wdt.date.set(LP_WDT_CLK_EN);
        wdt.wprotect.write(LP_WDT_WKEY_UNLOCK);
        // Stage 0: interrupt. Stages 1..3: off.
        wdt.config0.write(LP_WDT_EN | (1 << LP_WDT_STG0_SHIFT));
        wdt.config1.write(stage0_ticks);
        wdt.wprotect.write(0);
        wdt.int_clr.write(u32::MAX);
        wdt.int_ena.set(LP_WDT_INT_STAGE0);
        wdt.feed.write(1);
        Self
    }

    /// Reloads the counter.
    pub fn feed(&self) {
        lp_wdt().feed.write(1);
    }

    /// Clears the stage 0 flag.
    pub fn clear_interrupt(&self) {
        lp_wdt().int_clr.write(u32::MAX);
    }

    /// Whether stage 0 fired.
    pub fn fired(&self) -> bool {
        lp_wdt().int_raw.read() & LP_WDT_INT_STAGE0 != 0
    }

    /// Stops the watchdog.
    pub fn disable(&self) {
        let wdt = lp_wdt();
        wdt.date.set(LP_WDT_CLK_EN);
        wdt.wprotect.write(LP_WDT_WKEY_UNLOCK);
        wdt.config0.clear(LP_WDT_EN);
        wdt.wprotect.write(0);
    }
}
