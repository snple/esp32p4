//! Voice activity detection on the LP I2S receive path (TRM chapter 66).
//!
//! The detector is not a block of its own: its registers live at the bottom of
//! the [`LP_I2S0`](super::i2s) page and it eats what the receiver stores. Every
//! [`SAMPLES_PER_EVENT`] sixteen-bit samples the three stages (energy gate,
//! FFT, long-term spectral divergence) run over the window that just filled and
//! the state machine moves. There is nothing to trigger: with [`Vad::enable`]
//! set and [`LpI2s`](super::i2s) receiving, events arrive on their own.
//!
//! ## Features
//!
//! - the four thresholds and the two counters that define the state machine,
//!   plus the initial-frame count that makes the detector learn the room's
//!   noise before it starts judging;
//! - [`Vad::state`] reads back everything the algorithm exposes: whether it
//!   currently hears speech, whether the frame passed the energy gate, both
//!   counters, the frame energy, the threshold it was compared against, the
//!   largest sample per sub-band, the learned noise floor;
//! - `VAD_DONE` and `VAD_RESET_DONE` interrupts, and manual single-frame mode
//!   ([`Vad::force_frame`]) for judging a frame that is already in the memory.
//!
//! ## Example
//!
//! ```ignore
//! use esp32p4_lp::lp::i2s::{ClockSource, LpI2s, Standard};
//! use esp32p4_lp::lp::vad::{Config, Vad};
//!
//! let i2s = LpI2s::init(5, 8, 15, Standard::MsbAligned);
//! i2s.set_clock(ClockSource::LpPeri, 2);
//! let vad = Vad::init(Config::default());
//! vad.enable();
//! i2s.start();
//!
//! while !vad.frame_done() {}
//! vad.clear_frame_done();
//! if vad.state().active {
//!     // the frame that just finished had speech in it
//! }
//! ```
//!
//! # What the board said
//!
//! Measured with `lp_vad`, which plays a hiss, a 1 kHz tone, the hiss again and
//! a chopped tone into the receiver:
//!
//! - **An event every 128 samples, not 256.** 1536 received words produced 24
//!   events, i.e. one per 64 words. Since a word carries two samples that is
//!   128 samples, half of the manual's 256-sample frame (most likely a 50%
//!   window hop). The reported energy covers exactly those 128 samples: a
//!   ±0x2000 tone in one channel reads `0x1_0000_0000`, which is
//!   `128 × 0x2000²` only if half the samples in the window are silent. It
//!   follows that `init_frame_num` counts 16 ms units, so the manual's 100-200
//!   initial frames are 1.6-3.2 s of audio rather than 3-6 s.
//! - **Both halves of a word are samples, left first.** A tone in the left
//!   channel alone and the same tone in the right alone are both heard, and a
//!   tone in both halves doubles the reported energy. There is no
//!   "pick one channel" mode to discover.
//! - **The done flag is a level**, not a pulse: it stays asserted until it is
//!   cleared and comes back with the next event, so a poller that clears blindly
//!   counts each event twice.
//! - **Learning from digital silence leaves the noise model empty**
//!   (`noise_std` reads zero) and the detector still works, but a faint hiss
//!   during the initial frames gives it a floor to measure against, which is
//!   what a real microphone provides.
//!
//! # Waking the chip
//!
//! `LP_I2S_WAKEUP` is bit 19 of the PMU's wake-up triggers
//! ([`WakeupSource::LP_I2S`](super::pmu::WakeupSource)), and on the LP side the
//! same event shows up in `LP_INTR.STATUS` bit 18. Both only fire while the
//! detector is in the "speech present" state, which is what the counters in
//! [`Config`] decide.

use esp32p4_pac::LP_I2S0;

/// Samples per frame in the manual's terms (TRM chapter 66). The board hands
/// the algorithm a window half that long — see [`SAMPLES_PER_EVENT`].
pub const FRAME_SAMPLES: u32 = 256;

/// Samples between two `VAD_DONE` events, measured: 64 received words of two
/// 16-bit samples each. At the 8 kHz the algorithm assumes that is 16 ms.
pub const SAMPLES_PER_EVENT: u32 = 128;

/// The sample rate the algorithm was designed for (TRM chapter 66).
pub const SAMPLE_RATE_HZ: u32 = 8_000;

/// `VAD_PARAM0.PARAM_INIT_FRAME_NUM` is 9 bits.
pub const INIT_FRAMES_MAX: u16 = 0x1ff;

/// The four thresholds and the two counters of the state machine.
///
/// The defaults are the register reset values, which are also what the manual's
/// tuning notes assume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Frames spent learning the noise floor before the first verdict. The
    /// manual suggests 100-200; shorter is allowed and simply means voice in
    /// those frames is ignored.
    pub init_frames: u16,
    /// Energy gate: a frame whose mean square is below this (times 256) skips
    /// the rest of the algorithm.
    pub min_energy: u16,
    /// Skip the pass-band energy check. In a quiet room the check lowers false
    /// triggers; with a narrow-band signal it raises misses, which is why the
    /// detector can be told to leave it out.
    pub skip_band_energy: bool,
    /// Speech frames needed to enter the "speech present" state.
    pub hangover_speech: u8,
    /// Silent frames needed to leave it again.
    pub hangover_silent: u8,
    /// Below this many speech frames in the speech state, one silent frame
    /// drops straight back to listening — the short-blip rejection.
    pub min_speech_count: u8,
    /// Above this many speech frames the detector stops trusting its old noise
    /// model and starts learning again.
    pub max_speech_count: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            init_frames: 200,
            min_energy: 5_000,
            skip_band_energy: false,
            hangover_speech: 3,
            hangover_silent: 30,
            min_speech_count: 3,
            max_speech_count: 100,
        }
    }
}

/// Everything the algorithm exposes about the frame that just finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct State {
    /// `VAD_FLAG`: the state machine is in "speech present".
    pub active: bool,
    /// `ENERGY_ENOUGH`: this frame passed the energy gate.
    pub energy_enough: bool,
    /// Speech-frame counter (`speech_count`).
    pub speech_count: u8,
    /// Silent-frame counter (`silent_count`).
    pub silent_count: u8,
    /// Largest sample the frame had in each of the three sub-bands.
    pub max_signal: [u16; 3],
    /// The frame's energy, 64-bit.
    pub energy: u64,
    /// The threshold this frame was compared against.
    pub threshold: u32,
    /// The learned noise floor.
    pub noise_std: u32,
}

/// The detector, once configured.
pub struct Vad {
    config: Config,
}

fn i2s() -> &'static esp32p4_pac::lp_i2s0::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_I2S0::PTR }
}

impl Vad {
    /// Writes the parameters and leaves the detector off.
    ///
    /// The LP I2S clocks have to be running first — [`LpI2s`](super::i2s)
    /// opens them, and the detector shares the block.
    pub fn init(config: Config) -> Self {
        assert!(
            config.init_frames <= INIT_FRAMES_MAX,
            "the initial-frame count is 9 bits"
        );
        assert!(
            config.hangover_speech < (1 << 5),
            "the speech threshold is 5 bits"
        );
        assert!(
            config.max_speech_count < (1 << 7),
            "the speech counter is 7 bits"
        );
        assert!(
            config.min_speech_count < (1 << 4),
            "the drop-out threshold is 4 bits"
        );

        let this = Self { config };
        this.apply_config();
        this.disable();
        this.clear_frame_done();
        this.clear_reset_done();
        this
    }

    /// The configuration in the registers, read back.
    pub fn config(&self) -> Config {
        let i2s = i2s();
        Config {
            init_frames: i2s.vad_param0.param_init_frame_num() as u16,
            min_energy: i2s.vad_param0.param_min_energy() as u16,
            skip_band_energy: i2s.vad_param1.param_skip_band_energy(),
            hangover_speech: i2s.vad_param1.param_hangover_speech() as u8,
            hangover_silent: i2s.vad_param1.param_hangover_silent() as u8,
            min_speech_count: i2s.vad_param1.param_min_speech_count() as u8,
            max_speech_count: i2s.vad_param1.param_max_speech_count() as u8,
        }
    }

    fn apply_config(&self) {
        let i2s = i2s();
        let config = self.config;
        i2s.vad_param0
            .write_param_init_frame_num(u32::from(config.init_frames));
        i2s.vad_param0
            .write_param_min_energy(u32::from(config.min_energy));
        i2s.vad_param1
            .write_param_hangover_speech(u32::from(config.hangover_speech));
        i2s.vad_param1
            .write_param_hangover_silent(u32::from(config.hangover_silent));
        i2s.vad_param1
            .write_param_min_speech_count(u32::from(config.min_speech_count));
        i2s.vad_param1
            .write_param_max_speech_count(u32::from(config.max_speech_count));
        if config.skip_band_energy {
            i2s.vad_param1.set_param_skip_band_energy();
        } else {
            i2s.vad_param1.clr_param_skip_band_energy();
        }
    }

    /// Starts judging every frame the receiver completes.
    pub fn enable(&self) {
        i2s().vad_conf.set_vad_en();
    }

    /// Stops judging. The counters and the state keep their values.
    pub fn disable(&self) {
        i2s().vad_conf.clr_vad_en();
    }

    /// Whether the detector is judging frames.
    pub fn enabled(&self) -> bool {
        i2s().vad_conf.vad_en()
    }

    /// Restarts the algorithm, throwing away what it learned about the room.
    ///
    /// The reset is asynchronous: poll [`Vad::reset_done`], or wait for the
    /// `VAD_RESET_DONE` interrupt.
    pub fn reset(&self) {
        i2s().vad_conf.trigger_vad_reset();
    }

    /// Whether the reset asked for by [`Vad::reset`] has finished.
    pub fn reset_done(&self) -> bool {
        i2s().int_raw.vad_reset_done_int_raw()
    }

    /// Clears the reset-done flag.
    pub fn clear_reset_done(&self) {
        i2s().int_clr.trigger_lp_vad_reset_done_int_clr();
    }

    /// Runs the algorithm over the frame currently in the memory, once.
    ///
    /// Manual mode: nothing is consumed from the memory, so the same frame can
    /// be re-judged after changing a parameter.
    pub fn force_frame(&self) {
        i2s().vad_conf.trigger_vad_force_start();
    }

    /// Whether a frame has been judged since the flag was last cleared.
    ///
    /// The flag is sticky, so this answers "at least one" until
    /// [`Vad::clear_frame_done`] is called.
    pub fn frame_done(&self) -> bool {
        i2s().int_raw.vad_done_int_raw()
    }

    /// Clears the frame-done flag.
    pub fn clear_frame_done(&self) {
        i2s().int_clr.trigger_lp_vad_done_int_clr();
    }

    /// Routes the frame-done event to the LP core's interrupt controller.
    pub fn enable_frame_interrupt(&self, enabled: bool) {
        let i2s = i2s();
        if enabled {
            i2s.int_ena.set_lp_vad_done_int_ena();
        } else {
            i2s.int_ena.clr_lp_vad_done_int_ena();
        }
    }

    /// What the last finished frame looked like.
    pub fn state(&self) -> State {
        let i2s = i2s();
        let result = i2s.vad_result.read_val();
        let observe = i2s.vad_ob0.read_val();
        State {
            active: result.vad_flag(),
            energy_enough: result.energy_enough(),
            speech_count: observe.speech_count_ob() as u8,
            silent_count: observe.silent_count_ob() as u8,
            max_signal: [
                i2s.vad_ob0.max_signal0_ob() as u16,
                i2s.vad_ob1.max_signal1_ob() as u16,
                i2s.vad_ob1.max_signal2_ob() as u16,
            ],
            energy: (u64::from(i2s.vad_ob8.energy_high_ob()) << 32)
                | u64::from(i2s.vad_ob7.energy_low_ob()),
            threshold: i2s.vad_ob6.threshold_ob(),
            noise_std: i2s.vad_ob4.noise_std_ob(),
        }
    }
}
