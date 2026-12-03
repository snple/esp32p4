//! LP touch sensor: the 14 capacitive channels (TRM chapter 61).
//!
//! Each channel charges and discharges the pad it is attached to at a fixed
//! rate; a finger on the electrode slows that rate down, so counting how long a
//! fixed number of charge cycles takes is the whole measurement. The counting
//! is done by the Touch FSM, in the always-on domain, which is what makes this
//! usable as a wake-up source and from the LP core.
//!
//! The block is split across three register pages: [`LP_PERI`] holds the clock
//! and reset gates, `LP_ANA_PERI` the analogue parameters, the per-channel
//! thresholds and the FSM's control bits, and `LP_TOUCH` the per-channel
//! results and interrupts.
//!
//! ## Features
//!
//! - one-shot measurement of a single channel ([`Touch::measure`]) and
//!   continuous scanning of any set of channels ([`Touch::start`]);
//! - both result kinds the hardware keeps: the raw filtered value
//!   ([`Data::Smooth`]) and the slowly-tracking baseline
//!   ([`Data::Benchmark`]);
//! - the hardware's own touch decision: a per-channel threshold plus the state
//!   bits in [`Touch::active`], cleared with [`Touch::clear_active`];
//! - the six interrupt sources of the block.
//!
//! ## Example
//!
//! ```ignore
//! use esp32p4_lp::lp::touch::{Config, Data, Touch};
//!
//! let touch = Touch::init(Config::default());
//! touch.enable(1 << channel);
//! let baseline = touch.measure(channel);
//! touch.set_threshold(channel, (baseline / 20).max(1));
//! touch.start();
//! if touch.active() & (1 << channel) != 0 { /* pressed */ }
//! ```
//!
//! # What the board said
//!
//! Measured with `lp_touch` on a v3.2 die, a finger on the GPIO6 header pin as
//! the electrode:
//!
//! - **A bare pin works as an electrode, and the change is enormous.**
//!   Channel 5 reads 3 485 counts on its own and **44 330** with a finger on it
//!   — 12.7x the baseline, against a noise floor of ±30. A proper touch pad adds
//!   a few tens of percent; a bare header pin has almost no capacitance to
//!   begin with, which is why the ratio is so extreme.
//! - **The bench check that does not need a finger**: `EN_CAL` swaps the pad for
//!   the on-die capacitor, and the reading follows it (3 484 -> 3 372 at step
//!   4). A front-end that is not running reads zero and ignores the capacitor.
//! - **A channel whose measurement cannot finish blocks the whole FSM.** On this
//!   board channel 10 (GPIO11) saturates at `0xffff` and never completes:
//!   `CHN_STATUS.SCAN_CURR` parks on it and no further `SCAN_DONE` arrives, so
//!   every other channel stops updating as well. The block's measurement timeout
//!   exists for exactly this; the driver leaves it off because forcing the FSM
//!   out of a stuck measurement needs a PMU hand-shake (`TOUCH_PWR_CNTL.
//!   FORCE_DONE` for a slow-clock tick), and silently skipping channels hides a
//!   misconfigured pad instead of reporting it.
//! - **`XPD_WAIT` is fifteen bits, not eight.** Clamping the power-on wait to
//!   8 bits (15 µs instead of 256 µs) makes the first measurements come out as
//!   zero with `MEAS_DONE` never asserted — which looks exactly like a broken
//!   front-end.
//! - **One scan is a few hundred microseconds.** With one channel enabled and
//!   the 32 µs interval, `SCAN_DONE` arrives every ~420 µs.
//!
//! # Pads
//!
//! The pads are the HP ones, GPIO2-GPIO15 for channels 1-14 (channel 0 is
//! internal and has no pin). They have to be left floating — plain GPIO
//! function, input and output off, no pulls — because the analogue front-end
//! drives them directly; the driver takes the channel number and does not touch
//! the IO MUX.
//!
//! # Clocking
//!
//! The FSM counts on `LP_DYN_FAST_CLK` and the measure interval on
//! `LP_DYN_SLOW_CLK`. [`Touch::init`] converts the microsecond constants in
//! [`Config`] with [`clock::fast_hz`] and [`clock::slow_hz`], so the numbers in
//! the registers stay proportions rather than absolute times.
//!
//! # Reading results
//!
//! `LP_ANA_PERI.TOUCH_MUX0` has two selectors in front of the result: which
//! frequency configuration (`FREQ_SEL`, always 0 here — the driver configures a
//! single one) and which of the two stored values (`DATA_SEL`,
//! [`Data::Benchmark`] or [`Data::Smooth`]). Both are read through the same
//! per-channel register, so [`Touch::read`] has to set the selectors first.

use esp32p4_pac::{LP_ANA_PERI, LP_PERI, LP_TOUCH, PMU};

use crate::lp::clock;

/// Touch channels on this die: channel 0 is internal, 1-14 are GPIO2-GPIO15.
pub const CHANNELS: u8 = 15;

/// Offset of the first per-channel result register in `LP_TOUCH`.
const RESULT_BASE: usize = 0x14;
/// Offset of the first per-channel threshold register in `LP_ANA_PERI`, one
/// `TH0/TH1/TH2` triple per channel (12 bytes each).
const THRESHOLD_BASE: usize = 0x144;
/// The threshold lives in the upper half of each `PADn_TH0` register.
const THRESHOLD_SHIFT: u32 = 16;
/// `PADn_DATA` is sixteen bits wide.
const RESULT_MASK: u32 = 0xffff;
/// How long [`Touch::measure`] waits for the FSM, in spin iterations — roughly
/// a millisecond at the LP core's clock.
const MEASURE_SPIN_LIMIT: u32 = 50_000;

/// Which of the two stored values to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Data {
    /// The filtered measurement: follows a finger immediately.
    Smooth,
    /// The slowly tracking baseline the threshold is relative to.
    Benchmark,
}

impl Data {
    /// `LP_ANA_TOUCH_DATA_SEL` value.
    fn select(self) -> u32 {
        match self {
            Self::Benchmark => 2,
            Self::Smooth => 3,
        }
    }
}

/// The analogue parameters of the single sample configuration the driver uses.
///
/// The defaults are ESP-IDF's (`TOUCH_SENSOR_V3_DEFAULT_SAMPLE_CONFIG` plus
/// `TOUCH_SENSOR_DEFAULT_BASIC_CONFIG`); the two `*_drv` fields are the
/// frequency tuning knobs and their defaults are the ES8311-era values IDF's
/// own tests pass down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Charge and discharge cycles per measurement. The reading is
    /// proportional to it — 500 gives roughly 5 000 counts on a bare pad.
    pub charge_times: u16,
    /// Scaling of the output: the reading is proportional to it as well.
    pub clock_div: u8,
    /// RC filter resistance, 0-3 (0 kΩ, 1.5 kΩ, 3 kΩ, 4.5 kΩ).
    pub filter_res: u8,
    /// RC filter capacitance in 20 fF steps, 0-127 (0 means off).
    pub filter_cap: u8,
    /// Low-speed driver strength, used while the high-speed one is off.
    pub low_drv: u8,
    /// High-speed driver strength.
    pub high_drv: u8,
    /// Internal LDO bias of the sensor, 0-15.
    pub bias_volt: u8,
    /// Time the sensor is powered before the first charge cycle, in µs.
    pub power_on_wait_us: u16,
    /// Gap between two measurements in continuous mode, in µs.
    pub interval_us: u16,
    /// Enables the on-die calibration capacitor instead of the pad. It is a
    /// debug feature: with it on, the sensor measures an internal capacitor and
    /// a finger changes nothing.
    pub internal_capacitor: Option<u8>,
}

impl Config {
    /// The values ESP-IDF ships.
    pub const fn esp_idf() -> Self {
        Self {
            charge_times: 500,
            clock_div: 1,
            filter_res: 1,
            filter_cap: 1,
            low_drv: 1,
            high_drv: 1,
            bias_volt: 5,
            power_on_wait_us: 256,
            interval_us: 32,
            internal_capacitor: None,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::esp_idf()
    }
}

fn ana() -> &'static esp32p4_pac::lp_ana_peri::RegisterBlock {
    // SAFETY: fixed MMIO blocks; these handles are views, not owners.
    unsafe { &*LP_ANA_PERI::PTR }
}

fn touch() -> &'static esp32p4_pac::lp_touch::RegisterBlock {
    // SAFETY: see `ana`.
    unsafe { &*LP_TOUCH::PTR }
}

fn peri() -> &'static esp32p4_pac::lp_peri::RegisterBlock {
    // SAFETY: see `ana`.
    unsafe { &*LP_PERI::PTR }
}

/// The touch controller, once configured and clocked.
pub struct Touch {
    config: Config,
    channels: u16,
}

impl Touch {
    /// Brings the block up: clock gate, reset, output gate, filter, and the
    /// analogue parameters of the single sample configuration.
    ///
    /// Nothing is measured until [`Touch::enable`] names the channels and
    /// something starts the FSM.
    pub fn init(config: Config) -> Self {
        assert!(config.clock_div > 0, "the output divider cannot be zero");
        assert!(config.filter_res < 4, "the RC resistance is two bits");
        assert!(config.filter_cap < 128, "the RC capacitance is seven bits");
        assert!(config.bias_volt < 16, "the LDO bias is four bits");
        assert!(
            config.low_drv < 16 && config.high_drv < 16,
            "the drivers are four bits"
        );

        let clk = &peri().clk_en;
        clk.set_ck_en_lp_touch();
        peri().reset_en.set_rst_en_lp_touch();
        peri().reset_en.clr_rst_en_lp_touch();

        let this = Self {
            config,
            channels: 0,
        };
        this.apply_config();

        // The filter and the touch decision it feeds. The defaults are IDF's
        // `TOUCH_SENSOR_DEFAULT_FILTER_CONFIG`.
        let ana = ana();
        ana.lp_ana_touch_filter1.set_lp_ana_touch_filter_en();
        ana.lp_ana_touch_filter1.write_lp_ana_touch_filter_mode(2);
        ana.lp_ana_touch_filter1.write_lp_ana_touch_smooth_lvl(1);
        ana.lp_ana_touch_filter1
            .write_lp_ana_touch_debounce_limit(2);
        ana.lp_ana_touch_filter1.write_lp_ana_touch_hysteresis(2);
        ana.lp_ana_touch_filter1.write_lp_ana_touch_noise_thres(2);
        ana.lp_ana_touch_filter1
            .write_lp_ana_touch_neg_noise_thres(2);
        ana.lp_ana_touch_filter1
            .write_lp_ana_touch_neg_noise_limit(5);

        // Frequency hopping off: one sample configuration.
        ana.lp_ana_touch_scan_ctrl2.clr_lp_ana_freq_scan_en();
        ana.lp_ana_touch_scan_ctrl2
            .write_lp_ana_freq_scan_cnt_limit(1);
        // No measurement timeout: with a floating pad the counter does finish,
        // and a timeout here would only mask a wrong parameter.
        ana.lp_ana_touch_scan_ctrl2.clr_lp_ana_touch_timeout_en();

        // Count the TOUCH_OUT pulses as a clock rather than sampling them.
        ana.lp_ana_touch_work.set_lp_ana_touch_out_sel();
        ana.lp_ana_touch_work.set_lp_ana_touch_out_gate();

        this.clear_interrupts();
        this.clear_active();
        this
    }

    /// The configuration as the registers hold it, read back.
    ///
    /// The two microsecond constants come back as they were given: what the
    /// registers keep is the converted tick count, which only means the same
    /// time at the same clock frequency.
    pub fn config(&self) -> Config {
        let ana = ana();
        Config {
            charge_times: ana.lp_ana_touch_work_meas_num.lp_ana_touch_meas_num0() as u16,
            clock_div: ana.lp_ana_touch_work.lp_ana_div_num0() as u8 + 1,
            filter_res: ana
                .lp_ana_touch_freq0_scan_para
                .lp_ana_touch_freq0_dres_lpf() as u8,
            filter_cap: ana
                .lp_ana_touch_freq0_scan_para
                .lp_ana_touch_freq0_dcap_lpf() as u8,
            low_drv: ana.lp_ana_touch_freq0_scan_para.lp_ana_touch_freq0_drv_ls() as u8,
            high_drv: ana.lp_ana_touch_freq0_scan_para.lp_ana_touch_freq0_drv_hs() as u8,
            bias_volt: ana.lp_ana_touch_freq0_scan_para.lp_ana_touch_freq0_dbias() as u8,
            power_on_wait_us: self.config.power_on_wait_us,
            interval_us: self.config.interval_us,
            internal_capacitor: self.config.internal_capacitor,
        }
    }

    fn apply_config(&self) {
        let ana = ana();
        let config = self.config;

        // Times, not cycle counts: the FSM runs on the LP fast clock and the
        // measurement interval on the LP slow one.
        // The field is fifteen bits, which is what makes ESP-IDF's 256 µs
        // default fit at any of the LP fast-clock sources.
        let fast_mhz = clock::fast_hz() / 1_000_000;
        let power_on_wait = u32::from(config.power_on_wait_us) * fast_mhz;
        ana.lp_ana_touch_scan_ctrl1
            .write_lp_ana_touch_xpd_wait(power_on_wait.min(0x7fff));
        let interval = u32::from(config.interval_us) * clock::slow_hz() / 1_000_000;
        // SAFETY: `PMU` is a fixed MMIO block.
        let pmu = unsafe { &*PMU::PTR };
        pmu.touch_pwr_cntl
            .write_touch_sleep_cycles(interval.min(0xffff));

        ana.lp_ana_touch_work_meas_num
            .write_lp_ana_touch_meas_num0(u32::from(config.charge_times));
        ana.lp_ana_touch_work
            .write_lp_ana_div_num0(u32::from(config.clock_div) - 1);
        let para = &ana.lp_ana_touch_freq0_scan_para;
        para.write_lp_ana_touch_freq0_dres_lpf(u32::from(config.filter_res));
        para.write_lp_ana_touch_freq0_dcap_lpf(u32::from(config.filter_cap));
        para.write_lp_ana_touch_freq0_drv_ls(u32::from(config.low_drv));
        para.write_lp_ana_touch_freq0_drv_hs(u32::from(config.high_drv));
        para.write_lp_ana_touch_freq0_dbias(u32::from(config.bias_volt));

        let ana_para = &ana.lp_ana_touch_ana_para;
        match config.internal_capacitor {
            Some(cap) => {
                ana_para.set_lp_ana_touch_touch_en_cal();
                ana_para.write_lp_ana_touch_touch_dcap_cal(u32::from(cap));
            }
            None => ana_para.clr_lp_ana_touch_touch_en_cal(),
        }
    }

    /// Swaps the measured capacitance from the pad to the on-die calibration
    /// capacitor, or back.
    ///
    /// `EN_CAL` disconnects the pad, so this is for checking the analogue path
    /// on its own: a finger makes no difference while it is engaged, but the
    /// reading does change with the capacitor value.
    pub fn set_internal_capacitor(&self, capacitor: Option<u8>) {
        let ana_para = &ana().lp_ana_touch_ana_para;
        match capacitor {
            Some(cap) => {
                ana_para.set_lp_ana_touch_touch_en_cal();
                ana_para.write_lp_ana_touch_touch_dcap_cal(u32::from(cap));
            }
            None => ana_para.clr_lp_ana_touch_touch_en_cal(),
        }
    }

    /// Names the channels the FSM scans; their pads must already be floating.
    ///
    /// Returns the mask that was in the register before, so a caller that
    /// borrows channels can put it back.
    pub fn enable(&mut self, channels: u16) -> u16 {
        let mask = channels & ((1 << CHANNELS) - 1);
        let ana = ana();
        ana.lp_ana_touch_scan_ctrl1
            .write_lp_ana_touch_scan_pad_map(u32::from(mask));
        ana.lp_ana_touch_filter2
            .write_lp_ana_touch_outen(u32::from(mask));
        let previous = self.channels;
        self.channels = mask;
        previous
    }

    /// Stops scanning and forgets the channel list.
    pub fn disable(&mut self) {
        self.stop();
        self.enable(0);
    }

    /// The channels currently being scanned.
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// The threshold above the benchmark that marks a channel as touched.
    ///
    /// The comparison is `smooth - benchmark > threshold`, so it is in the same
    /// counts as [`Touch::read`]; ESP-IDF's examples pick about 5 % of the
    /// benchmark.
    pub fn set_threshold(&self, channel: u8, threshold: u16) {
        assert!(channel < CHANNELS, "channel out of range");
        let register = THRESHOLD_BASE + 12 * usize::from(channel);
        // SAFETY: per-channel registers are only reachable by offset — the PAC
        // spells out fifteen identical register types — and the offset is
        // inside `LP_ANA_PERI`.
        let cell = (LP_ANA_PERI::PTR as usize + register) as *mut u32;
        // SAFETY: `LP_ANA_PERI` is mapped and the read is a plain word read.
        let current = unsafe { cell.read_volatile() };
        let value =
            (current & !(0xffff << THRESHOLD_SHIFT)) | (u32::from(threshold) << THRESHOLD_SHIFT);
        unsafe { cell.write_volatile(value) };
    }

    /// The threshold set by [`Touch::set_threshold`].
    pub fn threshold(&self, channel: u8) -> u16 {
        assert!(channel < CHANNELS, "channel out of range");
        let register = THRESHOLD_BASE + 12 * usize::from(channel);
        // SAFETY: see `set_threshold`.
        let cell = (LP_ANA_PERI::PTR as usize + register) as *const u32;
        let value = unsafe { cell.read_volatile() };
        (value >> THRESHOLD_SHIFT) as u16
    }

    /// Reads one stored value of a channel.
    pub fn read(&self, channel: u8, data: Data) -> u16 {
        assert!(channel < CHANNELS, "channel out of range");
        let ana = ana();
        ana.lp_ana_touch_mux0.write_lp_ana_touch_freq_sel(0);
        ana.lp_ana_touch_mux0
            .write_lp_ana_touch_data_sel(data.select());
        let register = RESULT_BASE + 4 * usize::from(channel);
        // SAFETY: `LP_TOUCH` is mapped; one word per channel, see `RESULT_BASE`.
        let cell = (LP_TOUCH::PTR as usize + register) as *const u32;
        (unsafe { cell.read_volatile() } & RESULT_MASK) as u16
    }

    /// Runs one measurement of `channel` and returns the filtered value.
    ///
    /// This is the software-triggered path: the FSM is put in one-shot mode,
    /// the channel is powered, and the call spins until the FSM reports done.
    pub fn measure(&self, channel: u8) -> u16 {
        assert!(channel < CHANNELS, "channel out of range");
        let ana = ana();
        ana.lp_ana_touch_mux0.clr_lp_ana_touch_fsm_en();
        ana.lp_ana_touch_mux0.set_lp_ana_touch_start_force();
        ana.lp_ana_touch_mux0.set_lp_ana_touch_done_force();
        let mask = 1u32 << channel;
        ana.lp_ana_touch_mux1.write_lp_ana_touch_xpd(mask);
        ana.lp_ana_touch_mux1.write_lp_ana_touch_start(mask);
        ana.lp_ana_touch_mux0.set_lp_ana_touch_start_en();
        ana.lp_ana_touch_mux0.clr_lp_ana_touch_start_en();
        // A measurement that never finishes means the pad is not connected to
        // anything the front-end can charge: spin for a bounded time so the
        // caller sees the stale value instead of hanging.
        let mut spins = 0u32;
        while !touch().chn_status.meas_done() {
            core::hint::spin_loop();
            spins += 1;
            if spins > MEASURE_SPIN_LIMIT {
                break;
            }
        }
        let value = self.read(channel, Data::Smooth);
        ana.lp_ana_touch_mux1.write_lp_ana_touch_xpd(0);
        value
    }

    /// Starts continuous scanning, driven by the block's own timer.
    pub fn start(&self) {
        let ana = ana();
        ana.lp_ana_touch_mux0.set_lp_ana_touch_fsm_en();
        ana.lp_ana_touch_mux0.clr_lp_ana_touch_done_force();
        ana.lp_ana_touch_mux0.clr_lp_ana_touch_start_force();
        // SAFETY: `PMU` is a fixed MMIO block.
        let pmu = unsafe { &*PMU::PTR };
        pmu.touch_pwr_cntl.set_touch_sleep_timer_en();
    }

    /// Stops continuous scanning.
    pub fn stop(&self) {
        // SAFETY: `PMU` is a fixed MMIO block.
        let pmu = unsafe { &*PMU::PTR };
        pmu.touch_pwr_cntl.clr_touch_sleep_timer_en();
        let ana = ana();
        ana.lp_ana_touch_mux0.clr_lp_ana_touch_fsm_en();
    }

    /// Whether a measurement has finished since the FSM was started.
    pub fn measured(&self) -> bool {
        touch().chn_status.meas_done()
    }

    /// The channels the hardware currently calls touched.
    pub fn active(&self) -> u16 {
        touch().chn_status.pad_active() as u16
    }

    /// Clears the touched state of every channel.
    pub fn clear_active(&self) {
        ana().lp_ana_touch_clr.trigger_lp_ana_touch_status_clr();
    }

    /// Forces the baseline of `channels` back to the current measurement.
    pub fn reset_benchmark(&self, channels: u16) {
        ana()
            .lp_ana_touch_clr
            .write_lp_ana_touch_channel_clr(u32::from(channels));
    }

    /// The raw interrupt flags: scan done, done, active, inactive, timeout,
    /// approach loop done — bits 0 to 5.
    pub fn interrupts(&self) -> u32 {
        touch().int_raw.read_bits()
    }

    /// Clears every interrupt flag.
    pub fn clear_interrupts(&self) {
        touch().int_clr.write_bits(u32::MAX);
    }

    /// The block's version register.
    pub fn version(&self) -> u32 {
        touch().date.rtc_date()
    }
}
