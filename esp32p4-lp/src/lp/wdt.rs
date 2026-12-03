//! LP watchdog.
//!
//! Four stages, each with a hold time in LP slow-clock ticks. Stage 0 is
//! configured as an interrupt here, which is what the drivers use to notice a
//! hung loop; later stages would reset the LP core or the whole chip.
//!
//! The configuration registers are key-protected: `WPROTECT` has to hold the
//! unlock key while they are written and the key has to be removed again,
//! otherwise a stray write can silently disarm the watchdog.

use esp32p4_pac::{
    LP_AON_CLKRST, LP_WDT,
    lp_aon_clkrst::LpAonclkrstLpRstEn,
    lp_wdt::{Config0, Config1, Date, Feed, IntClr, IntEna, IntRaw},
};

use crate::lp::clock;

/// Key that unlocks `CONFIG0..4` in `WPROTECT`.
const WKEY_UNLOCK: u32 = 0x50d8_3aa1;

fn wdt() -> &'static esp32p4_pac::lp_wdt::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_WDT::PTR }
}

/// The LP watchdog.
pub struct LpWdt;

impl LpWdt {
    /// Starts the watchdog with stage 0 firing an interrupt after
    /// `stage0_ticks` LP slow-clock ticks.
    pub fn init(stage0_ticks: u32) -> Self {
        clock::enable();
        // SAFETY: a fixed MMIO block.
        let rst = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_lp_rst_en;
        rst.modify_bits(|v| v | LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_WDT);
        rst.modify_bits(|v| v & !LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_WDT);

        let wdt = wdt();
        wdt.date.modify_bits(|v| v | Date::CLK_EN);
        wdt.wprotect.write_bits(WKEY_UNLOCK);
        // Stage 0: interrupt. Stages 1..3: off.
        wdt.config0
            .write_bits(Config0::WDT_EN | (1 << Config0::WDT_STG0_OFFSET));
        wdt.config1
            .write_bits(stage0_ticks & Config1::WDT_STG0_HOLD_MASK);
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
        wdt.int_ena.modify_bits(|v| v | IntEna::LP_WDT_INT_ENA);
        wdt.feed.write_bits(Feed::FEED);
        Self
    }

    /// Reloads the counter.
    pub fn feed(&self) {
        wdt().feed.write_bits(Feed::FEED);
    }

    /// Clears the stage 0 flag.
    pub fn clear_interrupt(&self) {
        wdt().int_clr.write_bits(IntClr::LP_WDT_INT_CLR);
    }

    /// Whether stage 0 fired.
    pub fn fired(&self) -> bool {
        wdt().int_raw.read_bits() & IntRaw::LP_WDT_INT_RAW != 0
    }

    /// Stops the watchdog.
    pub fn disable(&self) {
        let wdt = wdt();
        wdt.wprotect.write_bits(WKEY_UNLOCK);
        wdt.config0.modify_bits(|v| v & !Config0::WDT_EN);
        wdt.wprotect.write_bits(0);
    }
}
