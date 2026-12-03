//! LP temperature sensor.
//!
//! `LP_TSENS` measures the die temperature in the always-on domain and can
//! watch it on its own: a hardware timer samples the sensor and compares the
//! reading with a window, raising `LP_TSENS_INTR` when it leaves it. That is
//! the same monitor the HP driver
//! ([`tsens`](../esp32p4-hal/src/tsens.rs)) configures, but here the interrupt
//! goes to the LP core, so an LP image can sleep on it.
//!
//! ## Features
//!
//! - one reading (`raw`, `millidegrees`) or a range-corrected one (`update`);
//! - the five measurement ranges from the manual's table 64.4-1;
//! - the automatic monitor: sample rate, absolute or delta thresholds, and the
//!   wake interrupt with the side that tripped.
//!
//! ## Example
//!
//! ```ignore
//! use esp32p4_lp::lp::interrupt::{self, TSENS};
//! use esp32p4_lp::lp::tsens::{LpTsens, Range};
//!
//! let mut sensor = LpTsens::init();
//! sensor.set_range(Range::Normal);
//! let millidegrees = sensor.millidegrees();
//!
//! interrupt::register(TSENS, on_limit);
//! interrupt::enable(TSENS);
//! interrupt::enable_global();
//!
//! sensor.set_thresholds(0, 255);          // any reading is out of window
//! sensor.enable_monitoring(true);
//! sensor.enable_interrupt(true);
//! sensor.enable_sampling(true);
//! ```
//!
//! # Registers
//!
//! Two of the sensor's registers do not behave the way their names suggest:
//!
//! - `LP_TSENS_INT_ENA` is write-1-to-clear, so the interrupt is unmasked
//!   through `INT_ENA_W1TS` and masked through `INT_ENA_W1TC`;
//! - `CTRL.INT_EN` and `CTRL.WAKEUP_MASK` have no description in the manual;
//!   the monitor reaches the LP core with `INT_ENA_W1TS` alone, so they are
//!   left at their reset values.
//!
//! The measurement range lives in the analogue register file (`I2C_SAR_ADC`,
//! register 6, bits 3:0), which [`crate::lp::regi2c`] reaches from the LP side.
//!
//! # Pads
//!
//! None: the sensor is on-die. It shares the SAR ADC's analogue I2C bus, so
//! [`LpTsens::init`] powers that bus; doing so next to [`super::adc::LpAdc`] is
//! harmless.

use esp32p4_pac::{
    LP_PERI, LP_TSENS,
    lp_peri::{ClkEn, ResetEn},
    lp_tsens::{IntClr, IntEnaW1tc, IntEnaW1ts},
};

use crate::lp::delay::Delay;
use crate::lp::{clock, regi2c};

/// `I2C_SARADC_TSENS_DAC`: the low four bits of the analogue register at
/// address 0x6 select the measurement range.
const TSENS_DAC: u8 = 0x6;

/// How long the output needs to approach the die temperature after power-up or
/// a range change.
const SETTLE_US: u32 = 100;

fn tsens() -> &'static esp32p4_pac::lp_tsens::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_TSENS::PTR }
}

/// Measurement range of the sensor.
///
/// Each range trades span for accuracy: the narrower ranges step finer, which
/// is why a reading outside the current range has to be taken again in a
/// wider one. The values come from the reference manual's table 64.4-1.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Range {
    /// 50-125 °C, offset -2, ±3 °C.
    High,
    /// 20-100 °C, offset -1, ±2 °C.
    Warm,
    /// -10-80 °C, offset 0, ±1 °C.
    #[default]
    Normal,
    /// -30-50 °C, offset 1, ±2 °C.
    Cool,
    /// -40-20 °C, offset 2, ±3 °C.
    Cold,
}

impl Range {
    /// All ranges, narrowest span first.
    pub const ALL: [Self; 5] = [Self::High, Self::Warm, Self::Normal, Self::Cool, Self::Cold];

    /// Value the analogue block expects for this range.
    const fn dac(self) -> u8 {
        match self {
            Self::High => 5,
            Self::Warm => 7,
            Self::Normal => 15,
            Self::Cool => 11,
            Self::Cold => 10,
        }
    }

    /// Offset the conversion formula subtracts.
    const fn offset(self) -> i32 {
        match self {
            Self::High => -2,
            Self::Warm => -1,
            Self::Normal => 0,
            Self::Cool => 1,
            Self::Cold => 2,
        }
    }

    /// Temperatures this range covers, in whole degrees Celsius.
    pub const fn limits(self) -> (i32, i32) {
        match self {
            Self::High => (50, 125),
            Self::Warm => (20, 100),
            Self::Normal => (-10, 80),
            Self::Cool => (-30, 50),
            Self::Cold => (-40, 20),
        }
    }

    /// Range whose span covers `millidegrees`, preferring the current one when
    /// it already does.
    fn for_temperature(millidegrees: i32, current: Self) -> Self {
        let (low, high) = current.limits();
        if millidegrees >= low * 1_000 && millidegrees <= high * 1_000 {
            return current;
        }
        Self::ALL
            .into_iter()
            .find(|range| {
                let (low, high) = range.limits();
                millidegrees >= low * 1_000 && millidegrees <= high * 1_000
            })
            // Outside every span: keep the closest end, the reading is only
            // meaningful as "very hot" or "very cold" then.
            .unwrap_or(current)
    }
}

/// One temperature sensor.
pub struct LpTsens {
    range: Range,
}

impl LpTsens {
    /// Gates the clock, pulses the reset, powers the sensor and waits for the
    /// output to settle.
    pub fn init() -> Self {
        clock::enable();
        // SAFETY: a fixed MMIO block.
        let peri = unsafe { &*LP_PERI::PTR };

        peri.clk_en.modify_bits(|v| v | ClkEn::CK_EN_LP_TSENS);
        peri.reset_en.modify_bits(|v| v | ResetEn::RST_EN_LP_TSENS);
        peri.reset_en.modify_bits(|v| v & !ResetEn::RST_EN_LP_TSENS);

        regi2c::enable();
        regi2c::power_sar_analogue();

        let mut sensor = Self {
            range: Range::default(),
        };
        sensor.set_range(Range::default());
        tsens().ctrl.set_power_up();
        Delay::approximate_40mhz().delay_us(SETTLE_US);

        sensor
    }

    /// A handle that does not reconfigure the sensor.
    ///
    /// [`new`](Self::new) resets the block and waits for the output to
    /// settle, which must not happen from an interrupt handler. The handle
    /// does not know the configured range, so [`millidegrees`](Self::millidegrees)
    /// and [`update`](Self::update) belong on the owner, not on this handle.
    pub const fn handle() -> Self {
        Self {
            range: Range::Normal,
        }
    }

    /// Range the readings are currently taken in.
    #[inline]
    pub fn range(&self) -> Range {
        self.range
    }

    /// Switches the measurement range.
    ///
    /// Only the accuracy changes; the sensor keeps running. Give it about
    /// 100 µs before trusting the next reading, which [`update`](Self::update)
    /// does.
    pub fn set_range(&mut self, range: Range) {
        self.range = range;
        let value = regi2c::read_sar_adc(TSENS_DAC);
        regi2c::write_sar_adc(TSENS_DAC, (value & !0x0f) | range.dac());
    }

    /// Raw reading, valid for the current range.
    #[inline]
    pub fn raw(&self) -> u8 {
        tsens().ctrl.out() as u8
    }

    /// Temperature in the current range, in milli-degrees Celsius.
    ///
    /// Computed as `0.4386 * value - 27.88 * offset - 20.52` in fixed point,
    /// so it needs no floating point support.
    pub fn millidegrees(&self) -> i32 {
        let value = i32::from(self.raw());
        (4_386 * value - 278_800 * self.range.offset() - 205_200) / 10
    }

    /// Reads the temperature, switching the range if the reading does not fit
    /// the current one.
    ///
    /// Returns milli-degrees Celsius.
    pub fn update(&mut self) -> i32 {
        let mut millidegrees = self.millidegrees();
        let wanted = Range::for_temperature(millidegrees, self.range);
        if wanted != self.range {
            self.set_range(wanted);
            Delay::approximate_40mhz().delay_us(SETTLE_US);
            millidegrees = self.millidegrees();
        }
        millidegrees
    }

    /// Sets how often the hardware samples the temperature, in cycles of the
    /// low-power clock. `0xffff` is the slowest rate.
    pub fn set_sample_rate(&self, cycles: u16) {
        tsens().sample_rate.write_sample_rate(u32::from(cycles));
    }

    /// Enables or disables the hardware's own sampling, which the monitoring
    /// thresholds are compared against.
    pub fn enable_sampling(&self, enable: bool) {
        if enable {
            tsens().ctrl.set_sample_en();
        } else {
            tsens().ctrl.clr_sample_en();
        }
    }

    /// Whether the hardware's own sampling is running.
    #[inline]
    pub fn sampling(&self) -> bool {
        tsens().ctrl.sample_en()
    }

    /// Sets the monitoring thresholds, in raw sensor units.
    ///
    /// In absolute mode they are compared against the reading, in delta mode
    /// against the difference between two consecutive readings.
    pub fn set_thresholds(&self, low: u8, high: u8) {
        let wakeup = &tsens().wakeup_ctrl;
        wakeup.write_wakeup_th_low(u32::from(low));
        wakeup.write_wakeup_th_high(u32::from(high));
    }

    /// Enables or disables the monitoring comparison.
    pub fn enable_monitoring(&self, enable: bool) {
        if enable {
            tsens().wakeup_ctrl.set_wakeup_en();
        } else {
            tsens().wakeup_ctrl.clr_wakeup_en();
        }
    }

    /// Enables or disables the delta (relative) monitoring mode.
    ///
    /// Absolute mode (the default) wakes when the reading leaves the
    /// `low..high` window; delta mode wakes when it moves by more than the
    /// thresholds between two samples.
    pub fn set_monitoring_delta(&self, delta: bool) {
        if delta {
            tsens().wakeup_ctrl.set_wakeup_mode();
        } else {
            tsens().wakeup_ctrl.clr_wakeup_mode();
        }
    }

    /// Which side of the window tripped, or `None` while no trigger is latched.
    ///
    /// Absolute mode: `true` means above the high threshold, `false` below the
    /// low one. Delta mode: `true` means the reading rose by more than the
    /// high threshold, `false` that it fell by more than the low one.
    pub fn monitoring_reason(&self) -> Option<bool> {
        if !self.interrupt_pending() {
            return None;
        }
        Some(tsens().wakeup_ctrl.wakeup_over_upper_th())
    }

    /// Whether the monitoring interrupt is latched.
    #[inline]
    pub fn interrupt_pending(&self) -> bool {
        tsens().int_raw.cocpu_tsens_wake_int_raw()
    }

    /// Clears the latched monitoring interrupt.
    #[inline]
    pub fn clear_interrupt(&self) {
        tsens().int_clr.write_bits(IntClr::COCPU_TSENS_WAKE_INT_CLR);
    }

    /// Unmasks or masks the monitoring interrupt.
    ///
    /// `LP_TSENS_INTR` still has to be enabled on the LP core, with
    /// [`interrupt::enable`](super::interrupt::enable) and a handler.
    pub fn enable_interrupt(&self, enable: bool) {
        if enable {
            tsens()
                .int_ena_w1ts
                .write_bits(IntEnaW1ts::COCPU_TSENS_WAKE_INT_ENA_W1TS);
        } else {
            tsens()
                .int_ena_w1tc
                .write_bits(IntEnaW1tc::COCPU_TSENS_WAKE_INT_ENA_W1TC);
        }
    }

    /// The raw `LP_TSENS_CTRL` word, for diagnostics.
    #[inline]
    pub fn ctrl_word(&self) -> u32 {
        tsens().ctrl.read_bits()
    }

    /// The raw `LP_TSENS_INT_ENA` word, for diagnostics.
    #[inline]
    pub fn int_ena_word(&self) -> u32 {
        tsens().int_ena.read_bits()
    }

    /// The raw interrupt word, for diagnostics.
    #[inline]
    pub fn raw_interrupts(&self) -> u32 {
        tsens().int_raw.read_bits()
    }
}

impl Default for LpTsens {
    fn default() -> Self {
        Self::init()
    }
}
