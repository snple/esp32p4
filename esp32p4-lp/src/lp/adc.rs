//! LP ADC: the low-power SAR controllers.
//!
//! ESP32-P4 has two 12-bit SAR ADCs and four controllers around them. The two
//! HP controllers sit in [`adc`](../esp32p4-hal/src/adc.rs) and drive the
//! pattern-scan engine; the two LP controllers are what this module owns. Each
//! SAR is handed to exactly one of them: this driver writes
//! `MEASn_MUX.SARn_DIG_FORCE = 0` (ADC1) / `SARn_RTC_FORCE = 1` (ADC2), so a
//! unit must not be used here and through the HP driver at the same time.
//!
//! ## Features
//!
//! - software one-shot conversion: `start` / `is_done` / `read_result`, or
//!   `read_raw` which does all three;
//! - automatic threshold monitoring: the controller samples the channel on its
//!   own timer and raises `LPADC_COCPU_SARADCn_WAKE` when the result leaves the
//!   window — absolute (`Absolute`) or over two consecutive samples
//!   (`Delta`) — which wakes the LP core from `wfi` and, once the PMU stage
//!   exists, the chip from deep sleep;
//! - the per-channel attenuation, same four steps as the HP driver.
//!
//! ## Example
//!
//! ```ignore
//! use esp32p4_lp::lp::adc::{Attenuation, LpAdc, Monitor, Unit};
//!
//! let adc = LpAdc::new();
//! let code = adc.read_raw(Unit::Adc1, 0, Attenuation::_12dB);
//!
//! adc.start_monitor(Unit::Adc1, 0, Attenuation::_12dB, Monitor::absolute(500, 2_500));
//! interrupt::register(interrupt::ADC, on_threshold);
//! interrupt::enable(interrupt::ADC);
//! interrupt::enable_global();
//! while !adc.monitor_pending(Unit::Adc1) {}
//! let trigger = adc.monitor_trigger(Unit::Adc1);
//! ```
//!
//! # Clocking
//!
//! The controllers run off `LP_DYN_FAST_CLK`, not `LP_PERI_CLK` (TRM table
//! 11.2-7). Two cascaded dividers set the rates: `LP_PERI.ADC_CTRL` produces
//! `LPADC_CLK`, and `LPADC_READERn_CTRL.SARn_CLK_DIV` produces
//! `LPADC_SARCLK`. [`LpAdc::new`] writes the reset values of the first stage
//! (`LPADC_CLK = LP_DYN_FAST_CLK / 5`, 8 MHz with the 40 MHz crystal) and
//! ESP-IDF's one-shot value of the second, which keeps `LPADC_SARCLK` far
//! below the 5 MHz accuracy limit at every LP fast-clock source.
//! [`LpAdc::clock_hz`] reports the resulting `LPADC_CLK`: the monitor's
//! sample-rate divider counts it, so a rate of 2 kHz becomes a divider of
//! 4000.
//!
//! # The analogue trim
//!
//! A raw SAR reading is only meaningful after the per-unit, per-attenuation
//! **initial code** from the eFuse is written to the analogue register file:
//! without it the comparator starts from the wrong code and every reading
//! carries an offset of most of the input range (measured as a raw ~1970 for a
//! 0 V pad at 12 dB, against a correct ~2). [`LpAdc::start`] and
//! [`LpAdc::start_monitor`] therefore write `DREF` and the initial code
//! through [`regi2c`](super::regi2c) before every conversion, exactly like the
//! HP driver. Chips whose eFuse block is blank keep the reset values; there is
//! no self-calibration on the LP side.
//!
//! # Pads
//!
//! The ADC channels are the HP pads (GPIO16-23 for ADC1; GPIO49-53 for ADC2,
//! since the sixth channel's pad is not bonded on this package), not the LP
//! pads, so there is no [`LpPin`](super::gpio::LpPin) to pass in: the caller
//! picks the channel number. A digital output on the pad still reaches the SAR
//! — the example drives the pads that way — while a weak pull resistor does
//! not settle inside the sample window (a 3.3 V pull-up read ~1550 instead of
//! ~3420 in one test). The pad has to belong to the ADC, so nothing else may
//! route it through the GPIO matrix.
//!
//! # Interrupts
//!
//! The wake flag reaches the LP core only when
//! `LPADC_READERn_CTRL.SARn_INT_EN` is set: without it `LPADC_INT_ST` stays
//! zero and the monitor trips silently. Note also that `LPADC_INT_ENA` is
//! write-1-to-clear, so enables go through `INT_ENA_W1TS` and disables through
//! `INT_ENA_W1TC` — a plain read-modify-write on `INT_ENA` clears the very bit
//! it meant to set.

use esp32p4_pac::{
    EFUSE, LP_ADC, LP_PERI, PMU,
    lp_adc::{self, CocpuIntRaw, IntClr, IntEnaW1tc, IntEnaW1ts},
    lp_peri::{AdcCtrl, ClkEn, ResetEn},
};

use crate::lp::{clock, regi2c};

/// `LP_PERI.LPADC_FUNC_DIV_NUM`: `LPADC_CLK = LP_DYN_FAST_CLK / (value + 1)`,
/// written explicitly so [`LpAdc::clock_hz`] is true whatever a previous image
/// left behind.
const FUNCTIONAL_DIV: u32 = 4;

/// `LP_PERI.LPADC_SARn_DIV_NUM`: the second stage down to `LPADC_SARCLK`. The
/// reset value; the accuracy limit is 5 MHz on `LPADC_SARCLK`.
const SAR_DIV: u32 = 4;

/// `LPADC_READERn_CTRL.SARn_CLK_DIV`: the reader's own divider. ESP-IDF uses 2
/// for one-shot conversions in LP mode.
const READER_DIV: u32 = 2;

/// `LPADC_FORCE_WPD_SAR.force_xpd_sarn`: software control, forced on.
const SAR_POWER_ON: u32 = 3;

/// `LPADC_SARn_DREF` (analog register): the reference the initial code is
/// expressed in.
const SAR1_DREF: u8 = 0x2;
/// `LPADC_SAR2_DREF`.
const SAR2_DREF: u8 = 0x5;
/// `LPADC_SARn_INITIAL_CODE_LOW`.
const SAR1_INITIAL_CODE_LOW: u8 = 0x0;
/// `LPADC_SAR1_INITIAL_CODE_HIGH`: only the low nibble is the code.
const SAR1_INITIAL_CODE_HIGH: u8 = 0x1;
/// `LPADC_SAR2_INITIAL_CODE_LOW`.
const SAR2_INITIAL_CODE_LOW: u8 = 0x3;
/// `LPADC_SAR2_INITIAL_CODE_HIGH`: only the low nibble is the code.
const SAR2_INITIAL_CODE_HIGH: u8 = 0x4;

/// `DREF` value the trim registers are written with.
const SAR_DREF: u8 = 4;

/// Offset the eFuse initial code is expressed against; both ESP-IDF and the HP
/// driver add it to land in the SAR's code space.
const INIT_CODE_OFFSET: u32 = 1400;

/// Bounded waits for a conversion, in loop iterations. The slowest legal
/// `LPADC_SARCLK` is a few hundred kHz, so a conversion is well under a
/// millisecond; this is a hang guard, not a deadline.
const CONVERSION_SPIN: u32 = 1_000_000;

/// Bounded wait for `DONE` to drop after a start pulse. A conversion is a few
/// microseconds, so this is a hang guard for a controller that never started.
const DONE_CLEAR_SPIN: u32 = 10_000;

/// Highest code the 12-bit SAR produces.
pub const MAX_CODE: u16 = 0x0fff;

fn adc() -> &'static lp_adc::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_ADC::PTR }
}

/// Which SAR ADC a channel belongs to.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    /// ADC1, eight channels on GPIO16-GPIO23.
    Adc1,
    /// ADC2, six channels on GPIO49-GPIO54.
    Adc2,
}

impl Unit {
    /// Number of channels on this unit.
    #[inline]
    pub const fn channels(self) -> u8 {
        match self {
            Self::Adc1 => 8,
            Self::Adc2 => 6,
        }
    }

    /// Shift of this channel's two-bit field in `LPADC_ATTENn`.
    ///
    /// ADC2's pads are the internal channels 2-7, so its first channel starts
    /// at bit 4.
    #[inline]
    const fn atten_shift(self, channel: u8) -> u32 {
        match self {
            Self::Adc1 => channel as u32 * 2,
            Self::Adc2 => (channel as u32 + 2) * 2,
        }
    }

    /// Mask of this channel in `LPADC_MEASn_CTRL2.SARn_EN_PAD`.
    #[inline]
    const fn pad_mask(self, channel: u8) -> u32 {
        match self {
            Self::Adc1 => 1 << channel,
            Self::Adc2 => 1 << (channel + 2),
        }
    }
}

/// Input attenuation, i.e. how much of the input range reaches the SAR.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Attenuation {
    /// 0 dB: full scale ≈ 1.1 V.
    _0dB = 0,
    /// 2.5 dB: full scale ≈ 1.5 V.
    _2_5dB = 1,
    /// 6 dB: full scale ≈ 2.2 V.
    _6dB = 2,
    /// 12 dB: full scale ≈ 3.9 V, clamped by the supply in practice.
    _12dB = 3,
}

impl Attenuation {
    /// The datasheet full-scale voltage, for a raw-to-volts estimate.
    #[inline]
    pub const fn full_scale_mv(self) -> u32 {
        match self {
            Self::_0dB => 1100,
            Self::_2_5dB => 1500,
            Self::_6dB => 2200,
            Self::_12dB => 3900,
        }
    }

    /// All four attenuations, weakest first.
    pub const ALL: [Self; 4] = [Self::_0dB, Self::_2_5dB, Self::_6dB, Self::_12dB];
}

/// What the automatic monitor compares.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum MonitorMode {
    /// Compare each sample against [`Monitor::low`] and [`Monitor::high`].
    Absolute = 0,
    /// Compare the change between two consecutive samples against
    /// [`Monitor::low`] (decrease) and [`Monitor::high`] (increase).
    Delta = 1,
}

/// Threshold monitor configuration.
///
/// The monitor runs its own timer and does not store samples; the last
/// conversion is still readable with [`LpAdc::read_monitor_result`].
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Monitor {
    /// Absolute or change-of-sample comparison.
    pub mode: MonitorMode,
    /// Upper threshold (12-bit code). In [`MonitorMode::Absolute`] a sample
    /// above it triggers; in [`MonitorMode::Delta`] an increase above it does.
    pub high: u16,
    /// Lower threshold. Absolute: a sample below it triggers. Delta: a
    /// decrease below it triggers.
    pub low: u16,
    /// Samples per second the controller should take.
    pub rate_hz: u32,
}

impl Monitor {
    /// Trigger when a sample leaves `low..=high`.
    pub const fn absolute(low: u16, high: u16) -> Self {
        Self {
            mode: MonitorMode::Absolute,
            high,
            low,
            rate_hz: 1_000,
        }
    }

    /// Trigger when two consecutive samples move by more than `increase`
    /// upwards or `decrease` downwards.
    pub const fn delta(decrease: u16, increase: u16) -> Self {
        Self {
            mode: MonitorMode::Delta,
            high: increase,
            low: decrease,
            rate_hz: 1_000,
        }
    }

    /// Set the sample rate, in samples per second.
    pub const fn rate_hz(mut self, hz: u32) -> Self {
        self.rate_hz = hz;
        self
    }
}

/// Which side of the window the monitor tripped on.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trigger {
    /// Above [`Monitor::high`], or an increase in delta mode.
    High,
    /// Below [`Monitor::low`], or a decrease in delta mode.
    Low,
}

/// The two LP SAR controllers.
///
/// One handle owns both units: they share the analogue front end, the clock
/// dividers and the single wake-source selector (`WAKEUP_SEL`), which can only
/// point at one unit at a time.
pub struct LpAdc;

impl LpAdc {
    /// Gates the clock, resets the block and powers the analogue front end.
    ///
    /// The SARs themselves stay powered down until a conversion starts. The
    /// eFuse and the analogue I2C master are brought up as well: without the
    /// per-attenuation initial code from the eFuse the SAR starts from the
    /// wrong comparator code and every reading carries a large offset.
    pub fn new() -> Self {
        clock::enable();
        // SAFETY: fixed MMIO blocks.
        let peri = unsafe { &*LP_PERI::PTR };
        let pmu = unsafe { &*PMU::PTR };

        // The analogue front end (SAR comparators plus the I2C bus that holds
        // their trim registers) hangs off `PMU_RF_PWC`; the sequence is the
        // one the HP `regi2c` module uses: reset, power, release.
        pmu.rf_pwc.clr_perif_i2c_rstb();
        clock::spin(200);
        pmu.rf_pwc.set_xpd_perif_i2c();
        clock::spin(200);
        pmu.rf_pwc.set_perif_i2c_rstb();

        peri.clk_en
            .modify_bits(|v| v | ClkEn::CK_EN_LP_ADC | ClkEn::CK_EN_LP_EFUSE);
        peri.reset_en.modify_bits(|v| v | ResetEn::RST_EN_LP_ADC);
        peri.reset_en.modify_bits(|v| v & !ResetEn::RST_EN_LP_ADC);

        // First stage of the SAR clock: explicit, so `clock_hz` does not
        // depend on what ran before.
        peri.adc_ctrl.write_bits(
            (FUNCTIONAL_DIV << AdcCtrl::LPADC_FUNC_DIV_NUM_OFFSET)
                | (SAR_DIV << AdcCtrl::LPADC_SAR1_DIV_NUM_OFFSET)
                | (SAR_DIV << AdcCtrl::LPADC_SAR2_DIV_NUM_OFFSET),
        );

        let adc = adc();
        // `INT_ENA` is write-1-to-clear, so it cannot be cleared with a plain
        // write; the W1TC view is the one that deasserts every enable.
        adc.int_ena_w1tc.write_bits(u32::MAX);
        adc.int_clr.write_bits(u32::MAX);

        regi2c::enable();

        Self
    }

    /// A handle that does not touch the block.
    ///
    /// [`new`](Self::new) resets the controller, which must not happen from an
    /// interrupt handler that reads the trigger and clears the flag.
    pub const fn handle() -> Self {
        Self
    }

    /// `LPADC_CLK`, in hertz: the clock the monitor's rate divider counts.
    ///
    /// `LPADC_SARCLK`, the clock a conversion actually runs on, is this
    /// divided once more by [`READER_DIV`] + 1.
    pub fn clock_hz(&self) -> u32 {
        clock::fast_hz() / (FUNCTIONAL_DIV + 1)
    }

    /// Configure the channel and start one conversion.
    ///
    /// Returns immediately: poll [`LpAdc::is_done`] and read the result with
    /// [`LpAdc::read_result`], or let [`LpAdc::read_raw`] do both.
    pub fn start(&self, unit: Unit, channel: u8, attenuation: Attenuation) {
        assert!(
            channel < unit.channels(),
            "ADC{} has {} channels",
            unit as u8 + 1,
            unit.channels()
        );
        self.power_up(unit);
        self.set_channel(unit, channel, attenuation);
        self.apply_initial_code(unit, attenuation);

        let adc = adc();
        match unit {
            Unit::Adc1 => {
                // `SAR1_DIG_FORCE = 0`: the LP controller owns SAR1.
                adc.meas1_mux.clr_sar1_dig_force();
                adc.reader1_ctrl.write_sar1_clk_div(READER_DIV);
                let ctrl2 = &adc.meas1_ctrl2;
                ctrl2.set_meas1_start_force();
                ctrl2.set_sar1_en_pad_force();
                ctrl2.write_sar1_en_pad(unit.pad_mask(channel));
                ctrl2.clr_meas1_start_sar();
                ctrl2.set_meas1_start_sar();
            }
            Unit::Adc2 => {
                // `SAR2_RTC_FORCE = 1`: the LP controller owns SAR2.
                adc.meas2_mux.set_sar2_rtc_force();
                adc.reader2_ctrl.write_sar2_clk_div(READER_DIV);
                let ctrl2 = &adc.meas2_ctrl2;
                ctrl2.set_meas2_start_force();
                ctrl2.set_sar2_en_pad_force();
                ctrl2.write_sar2_en_pad(unit.pad_mask(channel));
                ctrl2.clr_meas2_start_sar();
                ctrl2.set_meas2_start_sar();
            }
        }
    }

    /// Whether the conversion started by [`LpAdc::start`] has finished.
    #[inline]
    pub fn is_done(&self, unit: Unit) -> bool {
        match unit {
            Unit::Adc1 => adc().meas1_ctrl2.meas1_done_sar(),
            Unit::Adc2 => adc().meas2_ctrl2.meas2_done_sar(),
        }
    }

    /// The 12-bit result of the last finished conversion.
    #[inline]
    pub fn read_result(&self, unit: Unit) -> u16 {
        let data = match unit {
            Unit::Adc1 => adc().meas1_ctrl2.meas1_data_sar(),
            Unit::Adc2 => adc().meas2_ctrl2.meas2_data_sar(),
        };
        (data as u16) & MAX_CODE
    }

    /// Read one raw sample, blocking until the conversion finishes.
    ///
    /// # Panics
    ///
    /// Panics if the conversion does not finish: either the channel is out of
    /// range or the SAR is not clocked/powered.
    pub fn read_raw(&self, unit: Unit, channel: u8, attenuation: Attenuation) -> u16 {
        self.start(unit, channel, attenuation);
        // `DONE` still holds the previous conversion for a few cycles after
        // the start pulse, so polling it right away would return stale data.
        let mut spins = 0u32;
        while self.is_done(unit) && spins < DONE_CLEAR_SPIN {
            spins += 1;
            core::hint::spin_loop();
        }
        spins = 0;
        while !self.is_done(unit) {
            spins += 1;
            assert!(spins < CONVERSION_SPIN, "LP ADC conversion timed out");
            core::hint::spin_loop();
        }
        self.read_result(unit)
    }

    /// Convert a raw code to millivolts with the nominal full-scale voltage.
    ///
    /// The offset code is applied by this driver, but the factory reference
    /// point and error polynomial that turn a code into millivolts are decoded
    /// only by the HP driver (`esp32p4_hal::adc::Calibration`), so this is the
    /// same nominal fallback the HP side uses on a blank eFuse.
    pub fn to_millivolts(attenuation: Attenuation, code: u16) -> u32 {
        u32::from(code) * attenuation.full_scale_mv() / u32::from(MAX_CODE)
    }

    /// Arm the automatic monitor on `channel`.
    ///
    /// The controller samples the channel every `1 / rate_hz` seconds on its
    /// own timer and sets `LPADC_COCPU_SARADCn_WAKE_INT_RAW` when a sample
    /// leaves the window. Only one unit can be the wake source at a time
    /// (`WAKEUP_SEL` is a single bit); arming the other unit moves the wake
    /// signal to it.
    ///
    /// Poll [`LpAdc::monitor_pending`], or register a handler on
    /// [`interrupt::ADC`](super::interrupt::ADC) to be woken from `wfi`.
    ///
    /// # Panics
    ///
    /// Panics if the channel is out of range, a threshold exceeds 12 bits, or
    /// `rate_hz` is zero. Rates the divider cannot express are clamped to the
    /// slowest it can.
    pub fn start_monitor(
        &self,
        unit: Unit,
        channel: u8,
        attenuation: Attenuation,
        monitor: Monitor,
    ) {
        assert!(
            channel < unit.channels(),
            "ADC{} has {} channels",
            unit as u8 + 1,
            unit.channels()
        );
        assert!(
            monitor.high <= MAX_CODE && monitor.low <= MAX_CODE,
            "thresholds are 12-bit codes"
        );
        assert!(monitor.rate_hz > 0, "the monitor needs a non-zero rate");
        let divider = (self.clock_hz() / monitor.rate_hz).clamp(1, 0xffff);

        self.power_up(unit);
        self.set_channel(unit, channel, attenuation);
        self.apply_initial_code(unit, attenuation);

        let adc = adc();
        // The wake source selector points at the unit being monitored.
        adc.wakeup_sel.write_bits(match unit {
            Unit::Adc1 => 0,
            Unit::Adc2 => lp_adc::WakeupSel::SAR_WAKEUP_SEL,
        });

        match unit {
            Unit::Adc1 => {
                adc.meas1_mux.clr_sar1_dig_force();
                adc.reader1_ctrl.write_sar1_clk_div(READER_DIV);
                // `INT_EN` is what connects the controller's interrupt to the
                // LP core; without it every wake flag goes unnoticed.
                adc.reader1_ctrl.set_sar1_int_en();
                adc.meas1_ctrl2.set_sar1_en_pad_force();
                adc.meas1_ctrl2.write_sar1_en_pad(unit.pad_mask(channel));
                adc.wakeup1
                    .write_bits(wakeup_word(0, monitor.high, monitor.low));
                adc.wakeup1
                    .modify_bits(|v| v | lp_adc::Wakeup1::SAR1_WAKEUP_EN);
                adc.wakeup1.modify_bits(|v| match monitor.mode {
                    MonitorMode::Absolute => v & !lp_adc::Wakeup1::SAR1_WAKEUP_MODE,
                    MonitorMode::Delta => v | lp_adc::Wakeup1::SAR1_WAKEUP_MODE,
                });
                adc.sar1_hw_wakeup
                    .write_bits(divider << lp_adc::Sar1HwWakeup::ADC1_HW_READ_RATE_I_OFFSET);
                adc.sar1_hw_wakeup
                    .modify_bits(|v| v | lp_adc::Sar1HwWakeup::ADC1_HW_READ_EN_I);
                adc.int_ena_w1ts
                    .write_bits(IntEnaW1ts::COCPU_SARADC1_WAKE_INT_ENA_W1TS);
            }
            Unit::Adc2 => {
                adc.meas2_mux.set_sar2_rtc_force();
                adc.reader2_ctrl.write_sar2_clk_div(READER_DIV);
                adc.reader2_ctrl.set_sar2_int_en();
                adc.meas2_ctrl2.set_sar2_en_pad_force();
                adc.meas2_ctrl2.write_sar2_en_pad(unit.pad_mask(channel));
                adc.wakeup2
                    .write_bits(wakeup_word(0, monitor.high, monitor.low));
                adc.wakeup2
                    .modify_bits(|v| v | lp_adc::Wakeup2::SAR2_WAKEUP_EN);
                adc.wakeup2.modify_bits(|v| match monitor.mode {
                    MonitorMode::Absolute => v & !lp_adc::Wakeup2::SAR2_WAKEUP_MODE,
                    MonitorMode::Delta => v | lp_adc::Wakeup2::SAR2_WAKEUP_MODE,
                });
                adc.sar2_hw_wakeup
                    .write_bits(divider << lp_adc::Sar2HwWakeup::ADC2_HW_READ_RATE_I_OFFSET);
                adc.sar2_hw_wakeup
                    .modify_bits(|v| v | lp_adc::Sar2HwWakeup::ADC2_HW_READ_EN_I);
                adc.int_ena_w1ts
                    .write_bits(IntEnaW1ts::COCPU_SARADC2_WAKE_INT_ENA_W1TS);
            }
        }
        // A stale flag from an earlier window would look like a fresh trigger.
        self.clear_interrupts();
    }

    /// Disarm the monitor of `unit` and drop its wake interrupt.
    pub fn stop_monitor(&self, unit: Unit) {
        let adc = adc();
        match unit {
            Unit::Adc1 => {
                adc.wakeup1.modify_bits(|v| {
                    v & !(lp_adc::Wakeup1::SAR1_WAKEUP_EN | lp_adc::Wakeup1::SAR1_WAKEUP_MODE)
                });
                adc.sar1_hw_wakeup
                    .modify_bits(|v| v & !lp_adc::Sar1HwWakeup::ADC1_HW_READ_EN_I);
                adc.int_ena_w1tc
                    .write_bits(IntEnaW1tc::COCPU_SARADC1_WAKE_INT_ENA_W1TC);
            }
            Unit::Adc2 => {
                adc.wakeup2.modify_bits(|v| {
                    v & !(lp_adc::Wakeup2::SAR2_WAKEUP_EN | lp_adc::Wakeup2::SAR2_WAKEUP_MODE)
                });
                adc.sar2_hw_wakeup
                    .modify_bits(|v| v & !lp_adc::Sar2HwWakeup::ADC2_HW_READ_EN_I);
                adc.int_ena_w1tc
                    .write_bits(IntEnaW1tc::COCPU_SARADC2_WAKE_INT_ENA_W1TC);
            }
        }
        self.clear_wake_interrupt(unit);
    }

    /// Whether the monitor of `unit` has raised a trigger.
    #[inline]
    pub fn monitor_pending(&self, unit: Unit) -> bool {
        let raw = adc().cocpu_int_raw.read_bits();
        match unit {
            Unit::Adc1 => raw & CocpuIntRaw::COCPU_SARADC1_WAKE_INT_RAW != 0,
            Unit::Adc2 => raw & CocpuIntRaw::COCPU_SARADC2_WAKE_INT_RAW != 0,
        }
    }

    /// Which side tripped, in the same read that clears the flag.
    ///
    /// Returns `None` when no trigger was pending.
    pub fn monitor_trigger(&self, unit: Unit) -> Option<Trigger> {
        if !self.monitor_pending(unit) {
            return None;
        }
        let adc = adc();
        let trigger = match unit {
            Unit::Adc1 => {
                if adc.wakeup1.sar1_wakeup_over_upper_th() {
                    Trigger::High
                } else {
                    Trigger::Low
                }
            }
            Unit::Adc2 => {
                if adc.wakeup2.sar2_wakeup_over_upper_th() {
                    Trigger::High
                } else {
                    Trigger::Low
                }
            }
        };
        self.clear_wake_interrupt(unit);
        Some(trigger)
    }

    /// Clears the wake flag of `unit`.
    pub fn clear_wake_interrupt(&self, unit: Unit) {
        let adc = adc();
        match unit {
            Unit::Adc1 => adc.int_clr.write_bits(IntClr::COCPU_SARADC1_WAKE_INT_CLR),
            Unit::Adc2 => adc.int_clr.write_bits(IntClr::COCPU_SARADC2_WAKE_INT_CLR),
        }
    }

    /// The last conversion the monitor took. The monitor stores no history.
    #[inline]
    pub fn read_monitor_result(&self, unit: Unit) -> u16 {
        self.read_result(unit)
    }

    /// The raw interrupt word, for diagnostics.
    #[inline]
    pub fn raw_interrupts(&self) -> u32 {
        adc().cocpu_int_raw.read_bits()
    }

    /// Clears every interrupt flag of the block.
    pub fn clear_interrupts(&self) {
        adc().int_clr.write_bits(u32::MAX);
    }

    /// Power the SAR of `unit` on and keep it on.
    fn power_up(&self, unit: Unit) {
        let adc = adc();
        match unit {
            Unit::Adc1 => {
                adc.force_wpd_sar.write_force_xpd_sar1(SAR_POWER_ON);
                // The HP block's copy of the same switch: the HP driver has to
                // set both for a conversion to start on this die.
                // SAFETY: fixed MMIO block owned by the ADC, not by any caller.
                unsafe { &*esp32p4_pac::ADC::PTR }
                    .ctrl
                    .write_xpd_sar1_force(SAR_POWER_ON);
            }
            Unit::Adc2 => {
                adc.force_wpd_sar.write_force_xpd_sar2(SAR_POWER_ON);
                // SAFETY: see above.
                unsafe { &*esp32p4_pac::ADC::PTR }
                    .ctrl
                    .write_xpd_sar2_force(SAR_POWER_ON);
            }
        }
    }

    /// Hand the SAR the initial (offset) code for `attenuation`.
    ///
    /// Both the reference selection and the code go through the analogue I2C
    /// bus. Chips whose eFuse block was never programmed keep the reset values,
    /// so their raw readings are offset — there is no self-calibration on the
    /// LP side yet.
    fn apply_initial_code(&self, unit: Unit, attenuation: Attenuation) {
        let Some(code) = efuse_initial_code(unit, attenuation) else {
            return;
        };

        let (dref, low, high) = match unit {
            Unit::Adc1 => (SAR1_DREF, SAR1_INITIAL_CODE_LOW, SAR1_INITIAL_CODE_HIGH),
            Unit::Adc2 => (SAR2_DREF, SAR2_INITIAL_CODE_LOW, SAR2_INITIAL_CODE_HIGH),
        };
        let dref_value = regi2c::read_sar_adc(dref);
        regi2c::write_sar_adc(dref, (dref_value & !0x70) | (SAR_DREF << 4));
        regi2c::write_sar_adc(low, code as u8);
        let high_value = regi2c::read_sar_adc(high);
        regi2c::write_sar_adc(high, (high_value & !0x0f) | ((code >> 8) as u8 & 0x0f));
    }

    /// Select the channel and write its attenuation field.
    fn set_channel(&self, unit: Unit, channel: u8, attenuation: Attenuation) {
        let adc = adc();
        let shift = unit.atten_shift(channel);
        match unit {
            Unit::Adc1 => {
                let atten = &adc.atten1;
                atten.write_sar1_atten(
                    (atten.sar1_atten() & !(0b11 << shift)) | ((attenuation as u32) << shift),
                );
            }
            Unit::Adc2 => {
                let atten = &adc.atten2;
                atten.write_sar2_atten(
                    (atten.sar2_atten() & !(0b11 << shift)) | ((attenuation as u32) << shift),
                );
            }
        }
    }
}

/// The eFuse initial code of `unit` at `attenuation`, if the calibration block
/// carries the version that has the field.
///
/// Layout from `EFUSE_ADCn_AVE_INITCODE_ATTENx`; the HP driver decodes the
/// same words, see `esp32p4_hal::adc`.
fn efuse_initial_code(unit: Unit, attenuation: Attenuation) -> Option<u16> {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    let efuse = unsafe { &*EFUSE::PTR };
    let version = efuse.rd_mac_sys2.read_bits();
    let major = (version >> 11) & 0x3;
    let minor = (version >> 8) & 0x7;
    if major * 100 + minor < 1 {
        return None;
    }

    let part1_4 = efuse.rd_sys_part1_data4.read_bits();
    let part1_5 = efuse.rd_sys_part1_data5.read_bits();
    let part1_6 = efuse.rd_sys_part1_data6.read_bits();
    let raw = match (unit, attenuation) {
        (Unit::Adc1, Attenuation::_0dB) => bits(part1_4, 10, 0),
        (Unit::Adc1, Attenuation::_2_5dB) => bits(part1_4, 20, 10),
        (Unit::Adc1, Attenuation::_6dB) => bits(part1_4, 30, 20),
        (Unit::Adc1, Attenuation::_12dB) => bits(part1_4, 32, 30) | bits(part1_5, 8, 0) << 2,
        (Unit::Adc2, Attenuation::_0dB) => bits(part1_5, 18, 8),
        (Unit::Adc2, Attenuation::_2_5dB) => bits(part1_5, 28, 18),
        (Unit::Adc2, Attenuation::_6dB) => bits(part1_5, 32, 28) | bits(part1_6, 6, 0) << 4,
        (Unit::Adc2, Attenuation::_12dB) => bits(part1_6, 16, 6),
    };
    Some((raw + INIT_CODE_OFFSET) as u16)
}

/// Bits `[msb:lsb]` of `value` (`msb` is exclusive).
const fn bits(value: u32, msb: u32, lsb: u32) -> u32 {
    let shifted = value >> lsb;
    if msb >= 32 {
        shifted
    } else {
        shifted & ((1 << (msb - lsb)) - 1)
    }
}

impl Default for LpAdc {
    fn default() -> Self {
        Self::new()
    }
}

/// Build a `LPADC_WAKEn` word: no enable or mode bits, just the thresholds.
const fn wakeup_word(_unit: u32, high: u16, low: u16) -> u32 {
    ((high as u32) << lp_adc::Wakeup1::SAR1_WAKEUP_TH_HIGH_OFFSET)
        | ((low as u32) << lp_adc::Wakeup1::SAR1_WAKEUP_TH_LOW_OFFSET)
}
