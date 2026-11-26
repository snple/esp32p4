//! LP timer.
//!
//! A 48-bit counter in the always-on domain with two comparators. The counter
//! runs from the LP slow clock (`RTC_SLOW_CLK`, nominally 32 kHz from the
//! external crystal or ~150 kHz from the RC oscillator), so this is a
//! wall-clock timer, not a cycle counter.
//!
//! Comparator 0 is the one wired to the LP core: `LP_TIMER_LP_INT_RAW` bit 31
//! goes to interrupt id 27. The comparator fires once per target, so a
//! periodic tick has to re-arm from its handler.

use crate::lp::clock;
use crate::regs::{
    LP_AON_RST_EN_LP_TIMER, LP_TIMER_CLK_EN, LP_TIMER_INT_LP, LP_TIMER_UPDATE_CMD, lp_aon_clk,
    lp_timer,
};

/// The LP timer.
pub struct LpTimer;

impl LpTimer {
    /// Resets the block and leaves it counting.
    pub fn new() -> Self {
        clock::enable();
        let rst = &lp_aon_clk().rst_en;
        rst.set(LP_AON_RST_EN_LP_TIMER);
        rst.clear(LP_AON_RST_EN_LP_TIMER);

        let timer = lp_timer();
        timer.date.set(LP_TIMER_CLK_EN);
        timer.int_clr.write(u32::MAX);
        timer.lp_int_clr.write(u32::MAX);
        timer.lp_int_ena.write(0);
        Self
    }

    /// The 48-bit count.
    pub fn now(&self) -> u64 {
        let timer = lp_timer();
        let low = timer.buf0_low.read();
        let high = timer.buf0_high.read();
        (u64::from(high) << 32) | u64::from(low)
    }

    /// Arms comparator 0 for `ticks` from now and enables its interrupt.
    pub fn alarm_in(&self, ticks: u64) {
        let target = self.now().wrapping_add(ticks);
        let timer = lp_timer();
        timer.tar0_low.write(target as u32);
        timer.tar0_high.write((target >> 32) as u32);
        timer.update.write(LP_TIMER_UPDATE_CMD);
        timer.int_clr.write(u32::MAX);
        timer.lp_int_clr.write(u32::MAX);
        timer.lp_int_ena.set(LP_TIMER_INT_LP);
    }

    /// Disables comparator 0's interrupt.
    pub fn disarm(&self) {
        lp_timer().lp_int_ena.clear(LP_TIMER_INT_LP);
        lp_timer().lp_int_clr.write(u32::MAX);
    }

    /// Clears the comparator 0 flag.
    pub fn clear_interrupt(&self) {
        lp_timer().lp_int_clr.write(LP_TIMER_INT_LP);
    }
}

impl Default for LpTimer {
    fn default() -> Self {
        Self::new()
    }
}
