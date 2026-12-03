//! LP I2S receive path.
//!
//! The low-power I2S is a **receiver only**: BCK, WS and SD in, no DMA. Samples
//! land in the block's own 256 × 32-bit memory, which software pops a word at a
//! time — that memory, not a descriptor ring, is what makes the block usable
//! while the HP side is asleep. The VAD hangs off the same data path; this
//! module stops at "the samples are in memory".
//!
//! # What is configured
//!
//! [`LpI2s::init`] sets the block up as a TDM receiver in slave mode: BCK and WS
//! come from the master, one 16-bit sample per slot, two slots per frame. The
//! [`Standard`] picks where the word-select edge sits relative to the most
//! significant bit. That is what a digital microphone or a codec driving the bus looks
//! like, and it is what the `lp_i2s` example checks with a master bit-banged
//! from the HP side.
//!
//! Slave mode still needs the block clock: the reference manual requires
//! `LP_I2S_RX_CLK >= 8 × BCK`, and the clock is what the receiver samples with.
//! [`LpI2s::set_clock`] picks the source and divider; the default is `LP_PERI_CLK`
//! (the LP fast clock) at 20 MHz.
//!
//! # Reading
//!
//! [`available`](LpI2s::available) is the count of words waiting in the block's
//! memory, and every read of `LP_I2S + 0xc00` pops one. The hardware keeps a
//! read and a write pointer and overwrites the oldest word when the ring is
//! full, so a slow reader loses samples instead of stalling the receiver.

use esp32p4_pac::{LP_I2S0, LP_PERI};

/// Where the samples sit: `LP_I2S_RAM_BASE`, not a register in the block.
const RAM: *const u32 = 0x5012_5c00 as *const u32;

/// Words in that memory (256 × 32 bits). One word is one frame: the two
/// 16-bit channel samples share it, so the memory holds 256 frames.
pub const MEMORY_WORDS: u32 = 256;

fn i2s() -> &'static esp32p4_pac::lp_i2s0::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_I2S0::PTR }
}

/// The clock the receiver samples with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ClockSource {
    /// `LP_PERI_CLK`, the LP fast clock the HP side selected (40 MHz max).
    LpPeri,
    /// The 20 MHz crystal divided by two.
    XtalD2,
}

/// How the serial data sits inside its slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Standard {
    /// Philips: the word-select line changes one bit clock before the most
    /// significant bit, so the first bit of each slot belongs to the previous
    /// channel.
    Philips,
    /// MSB aligned: the word-select line changes together with the most
    /// significant bit, which is what a bit-banged master produces.
    MsbAligned,
}

/// A slave-mode TDM receiver.
pub struct LpI2s {
    /// Words per frame the receiver was set up for.
    channels: u32,
}

impl LpI2s {
    /// Takes the block, routes the three inputs and starts receiving.
    ///
    /// `bck`, `ws` and `sd` are LP GPIO numbers (0-15). The pads are put on the
    /// LP matrix as inputs; the master drives them.
    pub fn init(bck: u8, ws: u8, sd: u8, standard: Standard) -> Self {
        let this = Self::init_with_routed_pads(standard);
        crate::lp::gpio::route_input_pad(bck, crate::lp::gpio::Pull::Floating);
        crate::lp::gpio::route_input_pad(ws, crate::lp::gpio::Pull::Floating);
        crate::lp::gpio::route_input_pad(sd, crate::lp::gpio::Pull::Floating);
        crate::lp::gpio::connect_input(crate::lp::gpio::InputSignal::I2sIbitClk, bck);
        crate::lp::gpio::connect_input(crate::lp::gpio::InputSignal::I2sIws, ws);
        crate::lp::gpio::connect_input(crate::lp::gpio::InputSignal::I2sIData, sd);
        this
    }

    /// The same receiver, without touching the LP matrix.
    ///
    /// Useful when the pads were already routed (or when the pads are not the
    /// thing under test).
    pub fn init_with_routed_pads(standard: Standard) -> Self {
        // SAFETY: fixed MMIO blocks.
        let peri = unsafe { &*LP_PERI::PTR };
        peri.clk_en.set_ck_en_lp_i2s();
        peri.clk_en.set_ck_en_lp_i2s_rx();
        peri.reset_en.set_rst_en_lp_i2s();
        peri.reset_en.clr_rst_en_lp_i2s();

        let i2s = i2s();
        i2s.clk_gate.set_clk_en();
        i2s.clk_gate.set_rx_mem_cg_force_on();
        i2s.clk_gate.set_rx_reg_cg_force_on();
        i2s.int_ena.write_bits(0);
        i2s.int_clr.write_bits(u32::MAX);

        let this = Self { channels: 2 };
        this.apply_format(standard);
        this
    }

    /// Picks the receiver's clock source and divider.
    ///
    /// The reference manual's constraint is `LP_I2S_RX_CLK >= 8 × BCK`; a 20 MHz
    /// block clock is enough for a 48 kHz stereo bus (3.072 MHz BCK).
    pub fn set_clock(&self, source: ClockSource, divider: u32) {
        assert!(
            (2..=256).contains(&divider),
            "the LP I2S clock divider is 2-256"
        );
        // SAFETY: a fixed MMIO block, and only the receiver's own clock fields.
        let peri = unsafe { &*LP_PERI::PTR };
        peri.core_clk_sel.write_lp_i2s_rx_clk_sel(match source {
            ClockSource::LpPeri => 0,
            ClockSource::XtalD2 => 1,
        });
        // The field's encoding is 1-based: 0 means 256 and 1 means 2.
        let field = match divider {
            256 => 0,
            2 => 1,
            other => other,
        };
        peri.lp_i2s_rxclk_div_num
            .write_lp_i2s_rx_clkm_div_num(field);
        // Integer division: X and Z zero, Y one.
        peri.lp_i2s_rxclk_div_xyz.write_lp_i2s_rx_clkm_div_x(0);
        peri.lp_i2s_rxclk_div_xyz.write_lp_i2s_rx_clkm_div_y(1);
        peri.lp_i2s_rxclk_div_xyz.write_lp_i2s_rx_clkm_div_z(0);
    }

    /// Writes the receiver's format and resets its FIFOs.
    fn apply_format(&self, standard: Standard) {
        let i2s = i2s();
        i2s.rx_conf.trigger_rx_reset();
        i2s.rx_conf.trigger_rx_fifo_reset();
        i2s.rx_conf.trigger_rx_fifomem_reset();
        i2s.rx_conf.clr_rx_start();

        i2s.rx_conf.set_rx_slave_mod();
        i2s.rx_conf.set_rx_tdm_en();
        i2s.rx_conf.clr_rx_pdm_en();
        i2s.rx_pdm_conf.clr_rx_pdm2pcm_en();
        i2s.rx_conf.clr_rx_mono();
        i2s.rx_conf.clr_rx_bit_order();
        i2s.rx_conf.clr_rx_big_endian();
        i2s.rx_conf.clr_rx_ws_idle_pol();
        // `RX_STOP_MODE = 0`: only `RX_START` stops the receiver.
        i2s.rx_conf.write_rx_stop_mode(0);

        // 16-bit samples in 16-bit slots, two per frame, Philips layout.
        i2s.rx_conf1.write_rx_bits_mod(15);
        i2s.rx_conf1.write_rx_tdm_chan_bits(15);
        i2s.rx_conf1.write_rx_half_sample_bits(15);
        i2s.rx_conf1.write_rx_tdm_ws_width(15);
        i2s.rx_conf1.write_rx_bck_div_num(1);
        match standard {
            Standard::Philips => i2s.rx_conf1.set_rx_msb_shift(),
            Standard::MsbAligned => i2s.rx_conf1.clr_rx_msb_shift(),
        }

        i2s.rx_tdm_ctrl.write_rx_tdm_tot_chan_num(self.channels - 1);
        i2s.rx_tdm_ctrl.set_rx_tdm_pdm_chan0_en();
        i2s.rx_tdm_ctrl.set_rx_tdm_pdm_chan1_en();
    }

    /// Starts receiving. In slave mode the receiver waits for the master's BCK.
    pub fn start(&self) {
        let i2s = i2s();
        i2s.rx_conf.set_rx_update();
        while i2s.rx_conf.rx_update() {
            core::hint::spin_loop();
        }
        i2s.rx_conf.set_rx_start();
    }

    /// Stops receiving.
    pub fn stop(&self) {
        i2s().rx_conf.clr_rx_start();
    }

    /// Sets the word count at which the memory raises its threshold interrupt.
    ///
    /// The field is nine bits and the reset value is 63. It does **not** pace
    /// the VAD: with the threshold moved from 63 to 255 the detector still took
    /// a window every 64 words (measured, see [`super::vad`]).
    pub fn set_memory_threshold(&self, words: u32) {
        assert!(words < 512, "the memory threshold is nine bits");
        i2s().rx_mem_conf.write_rx_mem_threshold(words);
    }

    /// The memory threshold in words.
    pub fn memory_threshold(&self) -> u32 {
        i2s().rx_mem_conf.rx_mem_threshold()
    }

    /// Words waiting in the block's memory.
    pub fn available(&self) -> u32 {
        i2s().rx_mem_conf.rx_mem_fifo_cnt()
    }

    /// Pops one 32-bit word, or `None` when the memory is empty.
    ///
    /// One word is one frame, both channels in it: the left sample in the high
    /// half, the right one in the low half (measured on a v3.2 die with the two
    /// channels driven as complements, so the halves cannot be confused).
    pub fn pop(&self) -> Option<u32> {
        if self.available() == 0 {
            return None;
        }
        // SAFETY: the block's memory is a fixed address, and reading it is what
        // advances the hardware's read pointer.
        Some(unsafe { RAM.read_volatile() })
    }

    /// Pops words into `buffer`, returning how many were written.
    ///
    /// Stops at the first empty read rather than waiting, so a caller that polls
    /// keeps the LP core free.
    pub fn read(&self, buffer: &mut [u32]) -> usize {
        for (index, slot) in buffer.iter_mut().enumerate() {
            match self.pop() {
                Some(word) => *slot = word,
                None => return index,
            }
        }
        buffer.len()
    }

    /// The block's version register.
    pub fn version(&self) -> u32 {
        i2s().date.date()
    }
}
