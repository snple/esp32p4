//! LP timer.
//!
//! A 48-bit counter in the always-on domain with two comparators. The counter
//! runs from the LP slow clock (`RTC_SLOW_CLK`, nominally 32 kHz from the
//! external crystal or ~150 kHz from the RC oscillator), so this is a
//! wall-clock timer, not a cycle counter.
//!
//! Three details cost time on the board:
//!
//! - `BUF0` is a snapshot that only moves when the `UPDATE` command (bit 28,
//!   not bit 0) runs;
//! - comparator 0 only fires while `TAR_EN0` is set;
//! - the flag for comparator 0 is in `INT_RAW`/`INT_ENA`/`INT_CLR`, not in the
//!   `LP_INT_*` bank. TRM 19.6 is explicit: `INT_*` is "target time 0" and
//!   `LP_INT_*` is "target time 1", and only `tar0` is programmed here.

use esp32p4_pac::{
    LP_AON_CLKRST, LP_TIMER,
    lp_aon_clkrst::LpAonclkrstLpRstEn,
    lp_timer::{IntClr, IntEna, MainBuf0High, MainBuf0Low, Tar0High, Tar0Low, Update},
};

use crate::lp::clock;

fn timer() -> &'static esp32p4_pac::lp_timer::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_TIMER::PTR }
}

/// The LP timer.
pub struct LpTimer;

impl LpTimer {
    /// Resets the block and leaves it counting.
    pub fn init() -> Self {
        clock::enable();
        // SAFETY: a fixed MMIO block.
        let rst = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_lp_rst_en;
        rst.modify_bits(|v| v | LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_TIMER);
        rst.modify_bits(|v| v & !LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_TIMER);

        let timer = timer();
        timer
            .date
            .modify_bits(|v| v | esp32p4_pac::lp_timer::Date::CLK_EN);
        timer.int_clr.write_bits(u32::MAX);
        timer.lp_int_clr.write_bits(u32::MAX);
        timer.int_ena.write_bits(0);
        timer.lp_int_ena.write_bits(0);
        Self
    }

    /// A handle that does not touch the block.
    ///
    /// [`new`](Self::new) pulses the reset, which must not happen from an
    /// interrupt handler that re-arms the comparator.
    pub const fn handle() -> Self {
        Self
    }

    /// The 48-bit count.
    ///
    /// `BUF0` is a snapshot, not the live counter: it only changes when the
    /// `UPDATE` command runs, so every read latches first.
    pub fn now(&self) -> u64 {
        let timer = timer();
        timer.update.write_bits(Update::MAIN_TIMER_UPDATE);
        for _ in 0..8 {
            core::hint::spin_loop();
        }
        let low = timer.main_buf0_low.read_bits() & MainBuf0Low::MAIN_TIMER_BUF0_LOW_MASK;
        let high = timer.main_buf0_high.read_bits() & MainBuf0High::MAIN_TIMER_BUF0_HIGH_MASK;
        (u64::from(high) << 32) | u64::from(low)
    }

    /// Arms comparator 0 for `ticks` from now and enables its interrupt.
    pub fn alarm_in(&self, ticks: u64) {
        let target = self.now().wrapping_add(ticks);
        let timer = timer();
        let low_mask = Tar0Low::MAIN_TIMER_TAR_LOW0_MASK;
        let high_mask = Tar0High::MAIN_TIMER_TAR_HIGH0_MASK;
        timer.tar0_low.write_bits((target as u32) & low_mask);
        timer
            .tar0_high
            .write_bits(((target >> 32) as u32) & high_mask);
        timer.update.write_bits(Update::MAIN_TIMER_UPDATE);
        // `TAR_EN0` lives in `TAR0_HIGH`; setting it after the latch keeps the
        // comparator from being armed against the previous target.
        timer
            .tar0_high
            .modify_bits(|v| v | Tar0High::MAIN_TIMER_TAR_EN0);
        timer.int_clr.write_bits(u32::MAX);
        timer
            .int_ena
            .modify_bits(|v| v | IntEna::SOC_WAKEUP_INT_ENA);
    }

    /// Disables comparator 0's interrupt.
    pub fn disarm(&self) {
        let timer = timer();
        timer
            .int_ena
            .modify_bits(|v| v & !IntEna::SOC_WAKEUP_INT_ENA);
        timer.int_clr.write_bits(IntClr::SOC_WAKEUP_INT_CLR);
    }

    /// The comparator's own interrupt flags, for diagnostics. The comparator 0
    /// bank sits in the low byte, the comparator 1 bank (unused) eight bits up.
    pub fn word_interrupts(&self) -> u32 {
        timer().int_raw.read_bits() | (timer().lp_int_raw.read_bits() << 8)
    }

    /// Clears the comparator 0 flag.
    pub fn clear_interrupt(&self) {
        timer().int_clr.write_bits(IntClr::SOC_WAKEUP_INT_CLR);
    }
}

impl Default for LpTimer {
    fn default() -> Self {
        Self::init()
    }
}
