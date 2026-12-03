//! The true random number generator.
//!
//! `LP_TRNG` is a block of its own in the low-power peripheral space
//! (`0x5012_6000`), not the `LP_SYS.RNG_DATA` register the reference manual's
//! older chapter documents: from rev3 on the entropy source is a ring
//! oscillator with its own timer, and [`Rng::data`] reads `LP_TRNG.RNG_DATA`.
//!
//! # How it makes a number
//!
//! The noise is thermal — the reference manual names the SAR ADC's bit stream
//! and the asynchrony of `RC_FAST_CLK` as the two sources — so a read is only as
//! good as what is running. [`Rng::init`] starts the ring oscillator
//! (`RNG_SAMPLE_ENABLE`) and the block's internal timer (`RNG_TIMER_EN`, divider
//! `RNG_TIMER_PSCALE` = 255), which is the clock the asynchrony comes from. The
//! SAR ADC adds entropy when it happens to be on; nothing here needs it, but the
//! reference manual recommends it for the best quality — a program that wants
//! that can run the ADC (`adc` example) alongside.
//!
//! **Do not read faster than 1 MHz.** The manual asks for it: one bit of
//! entropy arrives per `RC_FAST_CLK` cycle, so a tighter loop reads fewer new
//! bits than it consumes. [`Rng::next_u32`] paces itself with a 1 µs wait;
//! [`Rng::data`] is the unpaced read for callers that are already slow.
//!
//! # What it costs, and what it survives
//!
//! The block lives in `PD_LP_PERI`, so it keeps its configuration across a light
//! sleep and comes back reset from a deep sleep that cuts that domain — the
//! driver has to be initialised again, which [`Rng::init`] is happy to do on the
//! same handle.
//!
//! ```ignore
//! let mut rng = Rng::init(dp.LP_TRNG);
//! let seed = rng.next_u32();
//! ```

use esp32p4_pac::{LP_PERI, LP_TRNG};

/// The divider the block's internal timer runs at, from ESP-IDF's
/// `RNG_LL_CFG_PSCALE`.
const TIMER_PSCALE: u32 = 255;

/// The true random number generator.
pub struct Rng {
    rng: LP_TRNG,
}

impl Rng {
    /// Turns the block's clock on, releases its reset and starts the noise
    /// source.
    ///
    /// Everything here is idempotent: calling it again after a sleep that reset
    /// the block restores the same configuration.
    pub fn init(rng: LP_TRNG) -> Self {
        // SAFETY: `LP_PERI` is a fixed register block and this only touches the
        // RNG's own gate bit.
        let peri = unsafe { &*LP_PERI::PTR };
        peri.clk_en.set_ck_en_rng();

        rng.rng_rstn.clr_rng_rstn();
        // The reset is asynchronous; the register is a plain level, so releasing
        // it and then configuring is enough — no delay is documented.
        rng.rng_rstn.set_rng_rstn();

        rng.rng_cfg.modify_bits(|v| {
            v | esp32p4_pac::lp_trng::RngCfg::RNG_TIMER_EN
                | (TIMER_PSCALE << esp32p4_pac::lp_trng::RngCfg::RNG_TIMER_PSCALE_OFFSET)
                | esp32p4_pac::lp_trng::RngCfg::RNG_SAMPLE_ENABLE
        });

        Self { rng }
    }

    /// Reads one 32-bit number, waiting a microsecond first so the source keeps
    /// up with the reader.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        crate::delay::delay_us(1);
        self.data()
    }

    /// Reads one 32-bit number without pacing.
    ///
    /// The raw read the driver itself uses; see the module documentation for why
    /// a loop around this should be no faster than 1 MHz.
    #[inline]
    pub fn data(&self) -> u32 {
        self.rng.rng_data.rng_data()
    }

    /// Fills `bytes` with random data.
    ///
    /// Words are read one at a time, so the length does not have to be a
    /// multiple of four; the tail is the low bytes of the last word.
    pub fn fill(&mut self, bytes: &mut [u8]) {
        for chunk in bytes.chunks_mut(4) {
            let word = self.next_u32().to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
    }

    /// The block's sample counter, which moves while the ring oscillator runs.
    ///
    /// A read-only diagnostic: a value that never changes across two reads a
    /// moment apart means the noise source is not running.
    #[inline]
    pub fn sample_count(&self) -> u32 {
        self.rng.rng_cfg.rng_sample_cnt()
    }

    /// The block's version register, as reported by the silicon.
    #[inline]
    pub fn version(&self) -> u32 {
        self.rng.rng_date.rng_date()
    }

    /// Gives the peripheral back.
    ///
    /// The block keeps running: nothing here is exclusive, and a caller that
    /// wanted the register block for something else is on its own.
    #[inline]
    pub fn free(self) -> LP_TRNG {
        self.rng
    }
}
