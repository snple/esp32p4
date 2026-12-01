//! Parallel IO controller (PARL_IO).
//!
//! PARL_IO is a generic parallel bus: a transmit and a receive half, each with
//! its own clock, that move data between a parallel port and memory through
//! GDMA-AXI. There is no CPU-visible data register, so every transfer goes
//! through [`crate::dma`] and an [`AxiTxChannel`](crate::dma::AxiTxChannel) /
//! [`AxiRxChannel`](crate::dma::AxiRxChannel) connected to
//! [`AxiPeripheral::Parlio`].
//!
//! # Features
//!
//! - Clock tree: XTAL, `RC_FAST`, `PLL_F160M` or an external pad clock, with an
//!   integer and fractional divider. [`TxConfig`] / [`RxConfig`] go in, a
//!   [`Clock`] with the resulting frequency comes out
//! - Bus widths of 1, 2, 4, 8 and 16 bits, optional bit-order inversion inside
//!   a byte, and separate shift / sample clock edges
//! - Transmit and receive with GDMA descriptor chains, including cache
//!   maintenance ([`ParlIo::tx_write`], [`ParlIo::rx_read`]); the `*_begin` /
//!   `*_wait` pairs allow full-duplex transfers
//! - Frame end from the configured bit length, or from the GDMA EOF signal
//!   (`TX_EOF_GEN_SEL`) / the external enable signal (`RX_EOF_GEN_SEL`)
//! - Receive modes: software enable, external level enable and the six external
//!   pulse sub-modes, with the enable signal taken from any RXD line
//! - Receive timeout that terminates a frame with a GDMA `ERR_EOF`, plus the
//!   FIFO-empty / FIFO-overflow interrupts
//!
//! # Example
//!
//! ```ignore
//! use esp32p4_hal::dma::{AxiDma, Descriptor};
//! use esp32p4_hal::gpio::signal::OutputSignal;
//! use esp32p4_hal::gpio::Pins;
//! use esp32p4_hal::parlio::{BusWidth, ClockSource, ParlIo, TxConfig};
//!
//! let hp = &dp.HP_SYS_CLKRST;
//! let pins = Pins::init(dp.GPIO, dp.IO_MUX, hp);
//! pins.pin::<20>().set_output_signal(OutputSignal::PARLIO_TX_CLK_PAD_OUT);
//! pins.pin::<21>().set_output_signal(OutputSignal::PARLIO_TX_DATA0_PAD_OUT);
//!
//! let parlio = ParlIo::init(dp.PARL_IO, hp);
//! let clock = parlio.tx_configure(
//!     hp,
//!     &dp.LP_AON_CLKRST,
//!     &TxConfig {
//!         clock_source: ClockSource::Xtal,
//!         clock_hz: 1_000_000,
//!         bus_width: BusWidth::Eight,
//!         ..TxConfig::default()
//!     },
//! )?;
//! assert_eq!(clock.clock_hz, 1_000_000);
//!
//! let dma = AxiDma::init(dp.AXI_DMA, hp);
//! let tx = dma.tx_channel::<0>();
//! let descriptors = [const { Descriptor::new() }; 2];
//! let payload = [0x5au8; 16];
//! parlio.tx_write(hp, &tx, &payload, &descriptors)?;
//! ```
//!
//! # Hardware Notes
//!
//! - The controller has two independent core clock domains, gated by
//!   `HP_SYS_CLKRST.PERI_CLK_CTRL117` (RX) and `PERI_CLK_CTRL118` (TX). The
//!   fractional divider of RX lives in `PERI_CLK_CTRL118`, the one of TX in
//!   `PERI_CLK_CTRL119`.
//! - `TX_BITLEN` and `RX_BITLEN` count **bits**, not bytes. The maximum in one
//!   frame is [`MAX_BITS_PER_FRAME`]; longer frames need `*_EOF_GEN_SEL`.
//! - `TX_START` is edge-triggered: once a frame has begun, clearing it does not
//!   stop the shifter. [`ParlIo::tx_wait`] therefore treats a timeout as an
//!   abort and resets the TX core.
//! - The TRM wants the core clock off while the frame is set up, `*_START`
//!   written, and the core clock enabled afterwards; this driver follows that
//!   order on every transaction, which is also why the `*_begin` / `*_wait`
//!   methods take `&HP_SYS_CLKRST`.
//! - RX has a `REG_UPDATE` latch and TX does not. It is written after every
//!   configuration and again after the per-transaction core reset.
//! - A frame ends at the DMA, not at a PARL_IO interrupt: RX reports success
//!   through [`RxInterrupt::SucEof`] and a hardware timeout through
//!   [`RxInterrupt::ErrEof`]. PARL_IO's own RX interrupt only covers FIFO
//!   overflow.
//! - `PARL_IO_TX_CS_CFG` (0x4C) is missing from the vendor SVD; the
//!   `parlio.svd` fragment adds it (v3.0+), so the PAC exposes
//!   `regs().tx_cs_cfg` with `TX_CS_START_DELAY` / `TX_CS_STOP_DELAY`. The
//!   driver currently leaves both at their reset value of zero, which frames
//!   `OutputSignal::PARLIO_TX_CS_PAD_OUT` around the data.
//! - PARL_IO sits on GDMA-AXI. An AHB channel accepts the same call at compile
//!   time but selects a different peripheral on the hardware, so use
//!   [`AxiDma`](crate::dma::AxiDma).

use core::cell::Cell;

use esp32p4_pac::{HP_SYS_CLKRST, Interrupt, LP_AON_CLKRST, PARL_IO, parl_io};

use crate::dma::{AxiPeripheral, Descriptor, ReceiveChannel, RxInterrupt, TransmitChannel};

/// Longest frame the `*_BITLEN` registers can describe, in bits.
pub const MAX_BITS_PER_FRAME: u32 = 0x7_ffff;

/// Highest IO clock the controller is rated for.
pub const MAX_IO_CLOCK_HZ: u32 = 40_000_000;

/// Fixed part of a transfer deadline, in microseconds.
const TRANSFER_HEAD_US: u64 = 20_000;

/// Clock feeding one direction's core.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ClockSource {
    /// The 40 MHz crystal.
    #[default]
    Xtal,
    /// `RC_FAST_CLK`, about 17.5 MHz.
    RcFast,
    /// `PLL_F160M`, 160 MHz. The reference clock gate is opened by the driver;
    /// the SPLL itself has to be running already.
    Pll160m,
    /// The clock on `PAD_CLK_TX` / `PAD_CLK_RX`, which makes this direction a
    /// slave of the device on the other side of the bus.
    External,
}

impl ClockSource {
    const fn field(self) -> u32 {
        match self {
            Self::Xtal => 0,
            Self::RcFast => 1,
            Self::Pll160m => 2,
            Self::External => 3,
        }
    }

    const fn internal_hz(self) -> u32 {
        match self {
            Self::Xtal => crate::clock::XTAL_HZ,
            Self::RcFast => crate::clock::RC_FAST_HZ,
            Self::Pll160m => 160_000_000,
            Self::External => 0,
        }
    }
}

/// Number of data lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u32)]
pub enum BusWidth {
    /// One data line.
    One = 0,
    /// Two data lines.
    Two = 1,
    /// Four data lines.
    Four = 2,
    /// Eight data lines.
    #[default]
    Eight = 3,
    /// Sixteen data lines.
    Sixteen = 4,
}

impl BusWidth {
    /// Bits moved per bus cycle.
    #[inline]
    pub const fn bits(self) -> u8 {
        1 << self as u32
    }

    const fn field(self) -> u32 {
        self as u32
    }
}

/// Edge on which the transmit half drives the data.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum TxClockEdge {
    /// Drive on the rising edge of the generated clock.
    #[default]
    Rising,
    /// Drive on the falling edge.
    Falling,
}

/// Edge on which the receive half samples the data.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum RxClockEdge {
    /// Sample on the falling edge, the hardware's reset behaviour.
    #[default]
    Falling,
    /// Sample on the rising edge.
    Rising,
}

/// How the receive half decides which bus cycles carry valid data.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum RxMode {
    /// Software controls the enable with `RX_SW_EN`; the frame ends after
    /// `RX_BITLEN` bits.
    #[default]
    Software,
    /// An external level enables sampling.
    Level {
        /// Whether the enable is active low (for example an I8080 chip select).
        active_low: bool,
    },
    /// An external pulse enables sampling.
    Pulse {
        /// Whether the start pulse itself is counted as data.
        start_included: bool,
        /// Whether the end pulse itself is counted as data.
        end_included: bool,
        /// Ignore the end pulse and finish after `RX_BITLEN` bits instead.
        end_by_length: bool,
        /// Whether the enable pulse is active low.
        inverted: bool,
    },
}

impl RxMode {
    /// `(RX_SMP_MODE_SEL, RX_PULSE_SUBMODE_SEL, RX_EXT_EN_INV)`.
    const fn fields(self) -> (u32, u32, bool) {
        match self {
            Self::Software => (2, 0, false),
            Self::Level { active_low } => (0, 0, active_low),
            Self::Pulse {
                start_included,
                end_included,
                end_by_length,
                inverted,
            } => {
                let mut submode = 0;
                let step = if end_by_length {
                    submode += 4;
                    1
                } else {
                    if !end_included {
                        submode += 1;
                    }
                    2
                };
                if !start_included {
                    submode += step;
                }
                (1, submode, inverted)
            }
        }
    }
}

/// Transmit configuration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct TxConfig {
    /// Clock source.
    pub clock_source: ClockSource,
    /// Clock the transmit half generates, in Hz. Ignored for
    /// [`ClockSource::External`].
    pub clock_hz: u32,
    /// Frequency of the clock on `PAD_CLK_TX` when
    /// [`clock_source`](Self::clock_source) is [`ClockSource::External`].
    pub external_clock_hz: u32,
    /// Data lines.
    pub bus_width: BusWidth,
    /// Edge on which the data is driven.
    pub clock_edge: TxClockEdge,
    /// Level driven while the bus is idle.
    pub idle_value: u16,
    /// Reverse the bit order inside each byte; only meaningful for 1-, 2- and
    /// 4-bit buses.
    pub reverse_bit_order: bool,
    /// End the frame on the GDMA EOF instead of `TX_BITLEN`. Needs silicon
    /// v3.0 and later.
    pub eof_from_dma: bool,
}

impl Default for TxConfig {
    fn default() -> Self {
        Self {
            clock_source: ClockSource::Xtal,
            clock_hz: 1_000_000,
            external_clock_hz: 0,
            bus_width: BusWidth::Eight,
            clock_edge: TxClockEdge::Rising,
            idle_value: 0,
            reverse_bit_order: false,
            eof_from_dma: false,
        }
    }
}

/// Receive configuration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct RxConfig {
    /// Clock source.
    pub clock_source: ClockSource,
    /// Clock the receive half generates in master mode, in Hz. Ignored for
    /// [`ClockSource::External`].
    pub clock_hz: u32,
    /// Frequency of the clock on `PAD_CLK_RX` when
    /// [`clock_source`](Self::clock_source) is [`ClockSource::External`].
    pub external_clock_hz: u32,
    /// Data lines.
    pub bus_width: BusWidth,
    /// Edge on which the data is sampled.
    pub clock_edge: RxClockEdge,
    /// What enables sampling.
    pub mode: RxMode,
    /// RXD line that carries the external enable for
    /// [`RxMode::Level`] and [`RxMode::Pulse`], 0–15.
    pub enable_line: u8,
    /// Reverse the bit order inside each byte; only meaningful for 1-, 2- and
    /// 4-bit buses.
    pub reverse_bit_order: bool,
    /// Enable the hardware receive timeout.
    pub timeout: bool,
    /// Timeout threshold in GDMA clock cycles; the field is 16 bits.
    pub timeout_threshold: u16,
    /// End the frame when the external enable goes inactive instead of after
    /// `RX_BITLEN` bits. Only the pulse sub-modes that exclude the end pulse
    /// support it.
    pub eof_from_enable: bool,
}

impl Default for RxConfig {
    fn default() -> Self {
        Self {
            clock_source: ClockSource::Xtal,
            clock_hz: 1_000_000,
            external_clock_hz: 0,
            bus_width: BusWidth::Eight,
            clock_edge: RxClockEdge::Falling,
            mode: RxMode::Software,
            enable_line: 0,
            reverse_bit_order: false,
            timeout: true,
            timeout_threshold: 0xffff,
            eof_from_enable: false,
        }
    }
}

/// The clock a direction runs at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Clock {
    /// Frequency of the selected source.
    pub source_hz: u32,
    /// Resulting IO clock, `source / (integer + numerator / denominator)`.
    pub clock_hz: u32,
    /// Integer part of the divider.
    pub integer: u32,
    /// Fraction numerator.
    pub numerator: u32,
    /// Fraction denominator.
    pub denominator: u32,
}

/// Interrupt sources of the controller.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Interrupts(u32);

impl Interrupts {
    /// No source.
    pub const NONE: Self = Self(0);
    /// The transmit FIFO ran empty.
    pub const TX_FIFO_EMPTY: Self = Self(1 << 0);
    /// The receive FIFO overflowed.
    pub const RX_FIFO_OVERFLOW: Self = Self(1 << 1);
    /// The transmit half finished a frame.
    pub const TX_EOF: Self = Self(1 << 2);

    /// Adds another source.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether `other` is part of this set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no source is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The raw register value.
    pub const fn raw(self) -> u32 {
        self.0
    }
}

/// Configuration and transfer errors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// The requested clock is zero, above [`MAX_IO_CLOCK_HZ`], or outside what
    /// the divider can produce from the selected source.
    ClockOutOfRange,
    /// The frame length is not a whole number of bus cycles.
    BusWidthMismatch,
    /// The frame does not fit [`MAX_BITS_PER_FRAME`] and bit-length EOF is in
    /// use.
    FrameTooLong,
    /// The idle value has bits outside the data bus.
    IdleValueTooWide,
    /// The external enable line is not 0–15.
    EnableLineOutOfRange,
    /// The requested EOF source is not available with the selected receive
    /// mode.
    UnsupportedEofSource,
    /// DMA EOF (TX) exists only on silicon v3.0 and later.
    UnsupportedRevision,
    /// The direction has not been configured yet.
    NotConfigured,
    /// The transfer did not finish before the driver's deadline.
    Timeout,
    /// The receive half's own timeout ended the frame with a GDMA `ERR_EOF`.
    RxTimeout,
    /// GDMA refused the transfer.
    Dma(crate::dma::Error),
}

/// A clock divider split into the two coefficients the hardware wants.
#[derive(Clone, Copy)]
struct Divider {
    integer: u32,
    numerator: u32,
    denominator: u32,
}

impl Divider {
    const fn unity() -> Self {
        Self {
            integer: 1,
            numerator: 0,
            denominator: 2,
        }
    }

    /// Splits `source / target` into an integer part and a fraction no larger
    /// than 1/2 with a denominator that fits eight bits.
    fn new(source_hz: u32, target_hz: u32) -> Result<Self, Error> {
        if source_hz == 0 || target_hz == 0 || target_hz > MAX_IO_CLOCK_HZ {
            return Err(Error::ClockOutOfRange);
        }
        let mut integer = source_hz / target_hz;
        if integer == 0 || integer > 256 {
            return Err(Error::ClockOutOfRange);
        }
        let remainder = source_hz % target_hz;
        if remainder == 0 {
            return Ok(Self {
                integer,
                numerator: 0,
                denominator: 2,
            });
        }

        let common = gcd(remainder, target_hz);
        let mut numerator = remainder / common;
        let mut denominator = target_hz / common;
        if denominator > 255 {
            // Scale the fraction to the widest denominator the field holds.
            numerator = ((u64::from(remainder) * 255 + u64::from(target_hz) / 2)
                / u64::from(target_hz)) as u32;
            denominator = 255;
            if numerator >= denominator {
                numerator = 0;
                integer += 1;
            }
        }
        if integer > 256 {
            return Err(Error::ClockOutOfRange);
        }
        Ok(Self {
            integer,
            numerator,
            denominator,
        })
    }

    fn clock_hz(self, source_hz: u32) -> u32 {
        let denominator = u64::from(self.denominator);
        let total = u64::from(self.integer) * denominator + u64::from(self.numerator);
        ((u64::from(source_hz) * denominator + total / 2) / total) as u32
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    a
}

/// The parallel IO controller.
pub struct ParlIo {
    parlio: PARL_IO,
    tx: Cell<Option<TxConfig>>,
    rx: Cell<Option<RxConfig>>,
    tx_hz: Cell<u32>,
    rx_hz: Cell<u32>,
    tx_bytes: Cell<u32>,
    rx_bytes: Cell<u32>,
}

impl ParlIo {
    /// The transmit interrupt source in the interrupt matrix.
    pub const TX_SOURCE: Interrupt = Interrupt::PARLIO_TX;
    /// The receive interrupt source in the interrupt matrix.
    pub const RX_SOURCE: Interrupt = Interrupt::PARLIO_RX;

    /// Opens the bus clock, resets the block and silences both halves.
    ///
    /// The core clocks stay off; each direction is brought up by
    /// [`tx_configure`](Self::tx_configure) /
    /// [`rx_configure`](Self::rx_configure).
    pub fn init(parlio: PARL_IO, clkrst: &HP_SYS_CLKRST) -> Self {
        clkrst.soc_clk_ctrl1.set_reg_parlio_sys_clk_en();
        clkrst.soc_clk_ctrl2.set_reg_parlio_apb_clk_en();
        clkrst.hp_rst_en2.set_reg_rst_en_parlio();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio();
        clkrst.peri_clk_ctrl117.clr_reg_parlio_rx_clk_en();
        clkrst.peri_clk_ctrl118.clr_reg_parlio_tx_clk_en();

        let this = Self {
            parlio,
            tx: Cell::new(None),
            rx: Cell::new(None),
            tx_hz: Cell::new(1),
            rx_hz: Cell::new(1),
            tx_bytes: Cell::new(0),
            rx_bytes: Cell::new(0),
        };
        let r = this.regs();
        r.fifo_cfg.set_tx_fifo_srst();
        r.fifo_cfg.clr_tx_fifo_srst();
        r.fifo_cfg.set_rx_fifo_srst();
        r.fifo_cfg.clr_rx_fifo_srst();
        r.int_ena.write_bits(0);
        this.clear_interrupts(
            Interrupts::TX_FIFO_EMPTY
                .with(Interrupts::RX_FIFO_OVERFLOW)
                .with(Interrupts::TX_EOF),
        );
        this
    }

    /// Obtains a handle without ownership checks.
    ///
    /// # Safety
    ///
    /// The caller must ensure the controller was initialised and that the
    /// returned handle is not used to reconfigure it concurrently.
    #[inline]
    pub unsafe fn steal() -> crate::Steal<Self> {
        crate::Steal(Self {
            parlio: unsafe { PARL_IO::steal() },
            tx: Cell::new(None),
            rx: Cell::new(None),
            tx_hz: Cell::new(1),
            rx_hz: Cell::new(1),
            tx_bytes: Cell::new(0),
            rx_bytes: Cell::new(0),
        })
    }

    /// The underlying register block.
    #[inline]
    pub fn regs(&self) -> &parl_io::RegisterBlock {
        &self.parlio
    }

    /// Returns the PAC peripheral.
    #[inline]
    pub fn release(self) -> PARL_IO {
        self.parlio
    }

    /// Configures the transmit half and returns the clock it will run at.
    ///
    /// The core clock is left off; the first
    /// [`tx_begin`](Self::tx_begin) turns it on after the frame starts. Do not
    /// reconfigure while a transfer is in flight.
    pub fn tx_configure(
        &self,
        clkrst: &HP_SYS_CLKRST,
        lpaon: &LP_AON_CLKRST,
        config: &TxConfig,
    ) -> Result<Clock, Error> {
        let data_mask = (1u32 << config.bus_width.bits()) - 1;
        if u32::from(config.idle_value) & !data_mask != 0 {
            return Err(Error::IdleValueTooWide);
        }
        if config.eof_from_dma && crate::efuse::chip_version().major() < 3 {
            return Err(Error::UnsupportedRevision);
        }

        let (source_hz, divider) = Self::clock_for(
            config.clock_source,
            config.clock_hz,
            config.external_clock_hz,
        )?;
        match config.clock_source {
            ClockSource::External => lpaon
                .lp_aonclkrst_hp_clk_ctrl
                .set_lp_aonclkrst_hp_pad_parlio_tx_clk_en(),
            _ => lpaon
                .lp_aonclkrst_hp_clk_ctrl
                .clr_lp_aonclkrst_hp_pad_parlio_tx_clk_en(),
        }
        if config.clock_source == ClockSource::Pll160m {
            clkrst.ref_clk_ctrl2.set_reg_ref_160m_clk_en();
        }

        // The divider is double buffered inside the core clock domain, so the
        // clock has to run while it is written.
        clkrst.peri_clk_ctrl118.set_reg_parlio_tx_clk_en();
        clkrst
            .peri_clk_ctrl118
            .write_reg_parlio_tx_clk_src_sel(config.clock_source.field());
        clkrst
            .peri_clk_ctrl118
            .write_reg_parlio_tx_clk_div_num(divider.integer - 1);
        clkrst
            .peri_clk_ctrl119
            .write_reg_parlio_tx_clk_div_denominator(divider.denominator);
        clkrst
            .peri_clk_ctrl119
            .write_reg_parlio_tx_clk_div_numerator(divider.numerator);
        clkrst.hp_rst_en2.set_reg_rst_en_parlio_tx();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio_tx();
        clkrst.peri_clk_ctrl118.clr_reg_parlio_tx_clk_en();

        let r = self.regs();
        r.fifo_cfg.set_tx_fifo_srst();
        r.fifo_cfg.clr_tx_fifo_srst();
        r.tx_data_cfg.write_tx_bus_wid_sel(config.bus_width.field());
        if config.reverse_bit_order {
            r.tx_data_cfg.set_tx_data_order_inv();
        } else {
            r.tx_data_cfg.clr_tx_data_order_inv();
        }
        r.tx_genrl_cfg
            .write_tx_idle_value(u32::from(config.idle_value));
        if config.eof_from_dma {
            r.tx_genrl_cfg.set_tx_eof_gen_sel();
        } else {
            r.tx_genrl_cfg.clr_tx_eof_gen_sel();
        }
        match config.clock_edge {
            TxClockEdge::Rising => {
                r.tx_clk_cfg.clr_tx_clk_i_inv();
                r.tx_clk_cfg.clr_tx_clk_o_inv();
            }
            TxClockEdge::Falling => {
                r.tx_clk_cfg.set_tx_clk_i_inv();
                r.tx_clk_cfg.set_tx_clk_o_inv();
            }
        }
        r.int_ena.clr_tx_eof_int_ena();
        r.int_ena.clr_tx_fifo_rempty_int_ena();
        r.int_clr.trigger_tx_eof_int_clr();
        r.int_clr.trigger_tx_fifo_rempty_int_clr();

        self.tx.set(Some(*config));
        self.tx_hz.set(divider.clock_hz(source_hz));
        Ok(Clock {
            source_hz,
            clock_hz: divider.clock_hz(source_hz),
            integer: divider.integer,
            numerator: divider.numerator,
            denominator: divider.denominator,
        })
    }

    /// Configures the receive half and returns the clock it will run at.
    ///
    /// The core clock is left off; the first
    /// [`rx_begin`](Self::rx_begin) turns it on after the frame starts. Do not
    /// reconfigure while a transfer is in flight.
    pub fn rx_configure(
        &self,
        clkrst: &HP_SYS_CLKRST,
        lpaon: &LP_AON_CLKRST,
        config: &RxConfig,
    ) -> Result<Clock, Error> {
        if config.enable_line > 15
            && matches!(config.mode, RxMode::Level { .. } | RxMode::Pulse { .. })
        {
            return Err(Error::EnableLineOutOfRange);
        }
        if config.eof_from_enable
            && !matches!(
                config.mode,
                RxMode::Pulse {
                    end_included: false,
                    end_by_length: false,
                    ..
                }
            )
        {
            return Err(Error::UnsupportedEofSource);
        }

        let (source_hz, divider) = Self::clock_for(
            config.clock_source,
            config.clock_hz,
            config.external_clock_hz,
        )?;
        match config.clock_source {
            ClockSource::External => lpaon
                .lp_aonclkrst_hp_clk_ctrl
                .set_lp_aonclkrst_hp_pad_parlio_rx_clk_en(),
            _ => lpaon
                .lp_aonclkrst_hp_clk_ctrl
                .clr_lp_aonclkrst_hp_pad_parlio_rx_clk_en(),
        }
        if config.clock_source == ClockSource::Pll160m {
            clkrst.ref_clk_ctrl2.set_reg_ref_160m_clk_en();
        }

        clkrst.peri_clk_ctrl117.set_reg_parlio_rx_clk_en();
        clkrst
            .peri_clk_ctrl117
            .write_reg_parlio_rx_clk_src_sel(config.clock_source.field());
        clkrst
            .peri_clk_ctrl117
            .write_reg_parlio_rx_clk_div_num(divider.integer - 1);
        clkrst
            .peri_clk_ctrl118
            .write_reg_parlio_rx_clk_div_denominator(divider.denominator);
        clkrst
            .peri_clk_ctrl118
            .write_reg_parlio_rx_clk_div_numerator(divider.numerator);
        clkrst.hp_rst_en2.set_reg_rst_en_parlio_rx();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio_rx();
        clkrst.peri_clk_ctrl117.clr_reg_parlio_rx_clk_en();

        let r = self.regs();
        r.fifo_cfg.set_rx_fifo_srst();
        r.fifo_cfg.clr_rx_fifo_srst();

        let (mode, submode, inverted) = config.mode.fields();
        r.rx_mode_cfg.write_rx_smp_mode_sel(mode);
        r.rx_mode_cfg.write_rx_pulse_submode_sel(submode);
        if inverted {
            r.rx_mode_cfg.set_rx_ext_en_inv();
        } else {
            r.rx_mode_cfg.clr_rx_ext_en_inv();
        }
        r.rx_mode_cfg
            .write_rx_ext_en_sel(u32::from(config.enable_line));
        r.rx_data_cfg.write_rx_bus_wid_sel(config.bus_width.field());
        if config.reverse_bit_order {
            r.rx_data_cfg.set_rx_data_order_inv();
        } else {
            r.rx_data_cfg.clr_rx_data_order_inv();
        }
        if config.eof_from_enable {
            r.rx_genrl_cfg.set_rx_eof_gen_sel();
        } else {
            r.rx_genrl_cfg.clr_rx_eof_gen_sel();
        }
        if config.timeout {
            r.rx_genrl_cfg.set_rx_timeout_en();
        } else {
            r.rx_genrl_cfg.clr_rx_timeout_en();
        }
        r.rx_genrl_cfg
            .write_rx_timeout_thres(u32::from(config.timeout_threshold));
        match config.clock_edge {
            RxClockEdge::Falling => {
                r.rx_clk_cfg.clr_rx_clk_i_inv();
                r.rx_clk_cfg.clr_rx_clk_o_inv();
            }
            RxClockEdge::Rising => {
                r.rx_clk_cfg.set_rx_clk_i_inv();
                r.rx_clk_cfg.set_rx_clk_o_inv();
            }
        }
        r.int_ena.clr_rx_fifo_wovf_int_ena();
        r.int_clr.trigger_rx_fifo_wovf_int_clr();
        self.rx_update();

        self.rx.set(Some(*config));
        self.rx_hz.set(divider.clock_hz(source_hz));
        Ok(Clock {
            source_hz,
            clock_hz: divider.clock_hz(source_hz),
            integer: divider.integer,
            numerator: divider.numerator,
            denominator: divider.denominator,
        })
    }

    /// Points the transmit DMA channel at `buffer`, starts the engine and the
    /// transmit half.
    ///
    /// Pair with [`tx_wait`](Self::tx_wait); [`tx_write`](Self::tx_write) is
    /// both in one call.
    pub fn tx_begin(
        &self,
        clkrst: &HP_SYS_CLKRST,
        dma: &impl TransmitChannel,
        buffer: &[u8],
        descriptors: &[Descriptor],
    ) -> Result<(), Error> {
        let config = self.tx.get().ok_or(Error::NotConfigured)?;
        if buffer.is_empty() {
            return Err(Error::Dma(crate::dma::Error::EmptyBuffer));
        }
        let bits = Self::frame_bits(buffer.len(), config.bus_width, config.eof_from_dma)?;
        self.tx_bytes.set(buffer.len() as u32);

        let r = self.regs();
        let chain = crate::dma::Chain::new(descriptors);
        chain
            .mount_eof(buffer.as_ptr() as *mut u8, buffer.len())
            .map_err(Error::Dma)?;
        crate::cache::writeback(buffer.as_ptr().cast(), buffer.len());

        // Start every frame from a clean core and FIFO, then program the
        // per-frame values; the reference driver does the same because the core
        // reset drops what was latched before it.
        clkrst.peri_clk_ctrl118.clr_reg_parlio_tx_clk_en();
        clkrst.hp_rst_en2.set_reg_rst_en_parlio_tx();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio_tx();
        r.fifo_cfg.set_tx_fifo_srst();
        r.fifo_cfg.clr_tx_fifo_srst();
        r.tx_genrl_cfg
            .write_tx_idle_value(u32::from(config.idle_value));
        if config.eof_from_dma {
            r.tx_genrl_cfg.set_tx_eof_gen_sel();
        } else {
            r.tx_genrl_cfg.clr_tx_eof_gen_sel();
            r.tx_data_cfg.write_tx_bitlen(bits);
        }
        r.int_clr.trigger_tx_eof_int_clr();
        r.int_clr.trigger_tx_fifo_rempty_int_clr();

        dma.connect_to(AxiPeripheral::Parlio);
        dma.reset_channel();
        dma.clear_all_interrupts();
        dma.start_chain(chain.head());

        // TX_READY says the FIFO has data; only then may the shifter start.
        let deadline = Self::deadline(self.tx_hz.get(), buffer.len(), 1);
        while !r.st.tx_ready() {
            if let Some(fault) = Self::tx_fault(dma) {
                self.tx_abort(clkrst, dma);
                return Err(Error::Dma(fault));
            }
            if crate::delay::micros() > deadline {
                self.tx_abort(clkrst, dma);
                return Err(Error::Timeout);
            }
            core::hint::spin_loop();
        }
        r.tx_start_cfg.set_tx_start();
        clkrst.peri_clk_ctrl118.set_reg_parlio_tx_clk_en();
        Ok(())
    }

    /// Waits for the frame started by [`tx_begin`](Self::tx_begin) to leave the
    /// shifter.
    pub fn tx_wait(&self, clkrst: &HP_SYS_CLKRST, dma: &impl TransmitChannel) -> Result<(), Error> {
        let r = self.regs();
        let deadline = Self::deadline(self.tx_hz.get(), self.tx_bytes.get() as usize, 2);
        loop {
            if r.int_raw.tx_eof_int_raw() {
                break;
            }
            if let Some(fault) = Self::tx_fault(dma) {
                self.tx_abort(clkrst, dma);
                return Err(Error::Dma(fault));
            }
            if crate::delay::micros() > deadline {
                self.tx_abort(clkrst, dma);
                return Err(Error::Timeout);
            }
            core::hint::spin_loop();
        }
        r.int_clr.trigger_tx_eof_int_clr();
        // Let the engine retire the last descriptor before the channel is
        // stopped, so the owner bits are written back.
        while !dma.idle() {
            if let Some(fault) = Self::tx_fault(dma) {
                self.tx_abort(clkrst, dma);
                return Err(Error::Dma(fault));
            }
            if crate::delay::micros() > deadline {
                self.tx_abort(clkrst, dma);
                return Err(Error::Timeout);
            }
            core::hint::spin_loop();
        }
        dma.stop_chain();
        clkrst.peri_clk_ctrl118.clr_reg_parlio_tx_clk_en();
        r.tx_start_cfg.clr_tx_start();
        Ok(())
    }

    /// Sends `buffer` and waits for the last bit to leave the shifter.
    #[inline]
    pub fn tx_write(
        &self,
        clkrst: &HP_SYS_CLKRST,
        dma: &impl TransmitChannel,
        buffer: &[u8],
        descriptors: &[Descriptor],
    ) -> Result<(), Error> {
        self.tx_begin(clkrst, dma, buffer, descriptors)?;
        self.tx_wait(clkrst, dma)
    }

    /// Points the receive DMA channel at `buffer` and starts the receive half.
    ///
    /// Pair with [`rx_wait`](Self::rx_wait); [`rx_read`](Self::rx_read) is both
    /// in one call. Full duplex starts RX before TX:
    ///
    /// ```ignore
    /// parlio.rx_begin(hp, &rx, &mut received, &rx_descriptors)?;
    /// parlio.tx_begin(hp, &tx, &sent, &tx_descriptors)?;
    /// parlio.tx_wait(hp, &tx)?;
    /// parlio.rx_wait(hp, &rx, &mut received)?;
    /// ```
    ///
    /// With [`RxConfig::eof_from_enable`], the frame ends at the external
    /// enable rather than at `RX_BITLEN`, so fewer than `buffer.len()` bytes may
    /// be valid; read the last descriptor's length for the real count.
    pub fn rx_begin(
        &self,
        clkrst: &HP_SYS_CLKRST,
        dma: &impl ReceiveChannel,
        buffer: &mut [u8],
        descriptors: &[Descriptor],
    ) -> Result<(), Error> {
        let config = self.rx.get().ok_or(Error::NotConfigured)?;
        if buffer.is_empty() {
            return Err(Error::Dma(crate::dma::Error::EmptyBuffer));
        }
        let bits = Self::frame_bits(buffer.len(), config.bus_width, config.eof_from_enable)?;
        self.rx_bytes.set(buffer.len() as u32);

        let r = self.regs();
        let chain = crate::dma::Chain::new(descriptors);
        chain
            .mount(buffer.as_mut_ptr(), buffer.len())
            .map_err(Error::Dma)?;
        crate::cache::writeback_invalidate(buffer.as_mut_ptr().cast(), buffer.len());

        // The core reset drops the latched configuration, so it is pushed
        // through REG_UPDATE again before every frame.
        clkrst.peri_clk_ctrl117.clr_reg_parlio_rx_clk_en();
        clkrst.hp_rst_en2.set_reg_rst_en_parlio_rx();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio_rx();
        r.fifo_cfg.set_rx_fifo_srst();
        r.fifo_cfg.clr_rx_fifo_srst();
        if !config.eof_from_enable {
            r.rx_data_cfg.write_rx_bitlen(bits);
        }
        self.rx_update();

        dma.connect_to(AxiPeripheral::Parlio);
        dma.reset_channel();
        dma.clear_all_interrupts();
        dma.start_chain(chain.head());

        if matches!(config.mode, RxMode::Software) {
            r.rx_mode_cfg.set_rx_sw_en();
        }
        r.rx_start_cfg.set_rx_start();
        clkrst.peri_clk_ctrl117.set_reg_parlio_rx_clk_en();
        Ok(())
    }

    /// Waits for the frame started by [`rx_begin`](Self::rx_begin), stops the
    /// channel and makes `buffer` readable.
    pub fn rx_wait(
        &self,
        clkrst: &HP_SYS_CLKRST,
        dma: &impl ReceiveChannel,
        buffer: &mut [u8],
    ) -> Result<(), Error> {
        let deadline = Self::deadline(self.rx_hz.get(), self.rx_bytes.get() as usize, 2);
        loop {
            if dma.interrupt_pending(RxInterrupt::SucEof) {
                break;
            }
            if dma.interrupt_pending(RxInterrupt::ErrEof) {
                self.rx_abort(clkrst, dma);
                crate::cache::invalidate(buffer.as_mut_ptr().cast(), buffer.len());
                return Err(Error::RxTimeout);
            }
            if let Some(fault) = Self::rx_fault(dma) {
                self.rx_abort(clkrst, dma);
                crate::cache::invalidate(buffer.as_mut_ptr().cast(), buffer.len());
                return Err(Error::Dma(fault));
            }
            if crate::delay::micros() > deadline {
                self.rx_abort(clkrst, dma);
                crate::cache::invalidate(buffer.as_mut_ptr().cast(), buffer.len());
                return Err(Error::Timeout);
            }
            core::hint::spin_loop();
        }
        while !dma.idle() {
            if crate::delay::micros() > deadline {
                self.rx_abort(clkrst, dma);
                crate::cache::invalidate(buffer.as_mut_ptr().cast(), buffer.len());
                return Err(Error::Timeout);
            }
            core::hint::spin_loop();
        }
        dma.stop_chain();
        dma.clear_interrupt(RxInterrupt::SucEof);
        dma.clear_interrupt(RxInterrupt::ErrEof);
        self.rx_stop(clkrst);
        crate::cache::invalidate(buffer.as_mut_ptr().cast(), buffer.len());
        Ok(())
    }

    /// Receives one frame into `buffer`.
    #[inline]
    pub fn rx_read(
        &self,
        clkrst: &HP_SYS_CLKRST,
        dma: &impl ReceiveChannel,
        buffer: &mut [u8],
        descriptors: &[Descriptor],
    ) -> Result<(), Error> {
        self.rx_begin(clkrst, dma, buffer, descriptors)?;
        self.rx_wait(clkrst, dma, buffer)
    }

    /// Whether the transmit FIFO holds data and the shifter may start.
    #[inline]
    pub fn tx_ready(&self) -> bool {
        self.regs().st.tx_ready()
    }

    /// Enables exactly the given interrupt sources.
    pub fn enable_interrupts(&self, sources: Interrupts) {
        let r = self.regs();
        if sources.contains(Interrupts::TX_FIFO_EMPTY) {
            r.int_ena.set_tx_fifo_rempty_int_ena();
        } else {
            r.int_ena.clr_tx_fifo_rempty_int_ena();
        }
        if sources.contains(Interrupts::RX_FIFO_OVERFLOW) {
            r.int_ena.set_rx_fifo_wovf_int_ena();
        } else {
            r.int_ena.clr_rx_fifo_wovf_int_ena();
        }
        if sources.contains(Interrupts::TX_EOF) {
            r.int_ena.set_tx_eof_int_ena();
        } else {
            r.int_ena.clr_tx_eof_int_ena();
        }
    }

    /// Disables every interrupt source.
    pub fn disable_interrupts(&self) {
        self.regs().int_ena.write_bits(0);
    }

    /// The latched interrupt sources.
    #[inline]
    pub fn interrupts(&self) -> Interrupts {
        Interrupts(self.regs().int_st.read_bits() & 0x7)
    }

    /// Acknowledges `sources`.
    pub fn clear_interrupts(&self, sources: Interrupts) {
        let r = self.regs();
        if sources.contains(Interrupts::TX_FIFO_EMPTY) {
            r.int_clr.trigger_tx_fifo_rempty_int_clr();
        }
        if sources.contains(Interrupts::RX_FIFO_OVERFLOW) {
            r.int_clr.trigger_rx_fifo_wovf_int_clr();
        }
        if sources.contains(Interrupts::TX_EOF) {
            r.int_clr.trigger_tx_eof_int_clr();
        }
    }

    fn tx_fault(dma: &impl TransmitChannel) -> Option<crate::dma::Error> {
        use crate::dma::TxInterrupt;

        if dma.interrupt_pending(TxInterrupt::DscrErr) {
            Some(crate::dma::Error::DescriptorError)
        } else if dma.interrupt_pending(TxInterrupt::FifoUnderflow)
            || dma.interrupt_pending(TxInterrupt::FifoOverflow)
        {
            Some(crate::dma::Error::Fifo)
        } else {
            None
        }
    }

    fn rx_fault(dma: &impl ReceiveChannel) -> Option<crate::dma::Error> {
        if dma.interrupt_pending(RxInterrupt::DscrErr) {
            Some(crate::dma::Error::DescriptorError)
        } else if dma.interrupt_pending(RxInterrupt::DscrEmpty) {
            Some(crate::dma::Error::DescriptorEmpty)
        } else if dma.interrupt_pending(RxInterrupt::FifoOverflow)
            || dma.interrupt_pending(RxInterrupt::FifoUnderflow)
        {
            Some(crate::dma::Error::Fifo)
        } else {
            None
        }
    }

    fn clock_for(
        source: ClockSource,
        clock_hz: u32,
        external_clock_hz: u32,
    ) -> Result<(u32, Divider), Error> {
        if source == ClockSource::External {
            if external_clock_hz == 0 || external_clock_hz > MAX_IO_CLOCK_HZ {
                return Err(Error::ClockOutOfRange);
            }
            Ok((external_clock_hz, Divider::unity()))
        } else {
            let source_hz = source.internal_hz();
            Ok((source_hz, Divider::new(source_hz, clock_hz)?))
        }
    }

    fn frame_bits(bytes: usize, width: BusWidth, from_dma: bool) -> Result<u32, Error> {
        let bits = u32::try_from(bytes)
            .ok()
            .and_then(|bytes| bytes.checked_mul(8))
            .ok_or(Error::FrameTooLong)?;
        if !bits.is_multiple_of(u32::from(width.bits())) {
            return Err(Error::BusWidthMismatch);
        }
        if !from_dma && bits > MAX_BITS_PER_FRAME {
            return Err(Error::FrameTooLong);
        }
        Ok(bits)
    }

    fn deadline(clock_hz: u32, bytes: usize, factor: u64) -> u64 {
        let bits = bytes as u64 * 8;
        let clock_hz = u64::from(clock_hz.max(1));
        let us = bits.saturating_mul(1_000_000) / clock_hz;
        crate::delay::micros() + us.saturating_mul(factor) + TRANSFER_HEAD_US
    }

    fn rx_update(&self) {
        let r = self.regs();
        r.reg_update.trigger_rx_reg_update();
        crate::spin::spin_wait("parlio rx register update", || {
            r.reg_update.read_bits() & parl_io::RegUpdate::RX_REG_UPDATE_MASK == 0
        });
    }

    fn rx_stop(&self, clkrst: &HP_SYS_CLKRST) {
        let r = self.regs();
        clkrst.peri_clk_ctrl117.clr_reg_parlio_rx_clk_en();
        r.rx_start_cfg.clr_rx_start();
        r.rx_mode_cfg.clr_rx_sw_en();
    }

    fn tx_abort(&self, clkrst: &HP_SYS_CLKRST, dma: &impl TransmitChannel) {
        dma.stop_chain();
        dma.clear_all_interrupts();
        let r = self.regs();
        clkrst.peri_clk_ctrl118.clr_reg_parlio_tx_clk_en();
        r.tx_start_cfg.clr_tx_start();
        clkrst.hp_rst_en2.set_reg_rst_en_parlio_tx();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio_tx();
        r.fifo_cfg.set_tx_fifo_srst();
        r.fifo_cfg.clr_tx_fifo_srst();
        r.int_clr.trigger_tx_eof_int_clr();
    }

    fn rx_abort(&self, clkrst: &HP_SYS_CLKRST, dma: &impl ReceiveChannel) {
        dma.stop_chain();
        dma.clear_all_interrupts();
        let r = self.regs();
        clkrst.peri_clk_ctrl117.clr_reg_parlio_rx_clk_en();
        r.rx_start_cfg.clr_rx_start();
        r.rx_mode_cfg.clr_rx_sw_en();
        clkrst.hp_rst_en2.set_reg_rst_en_parlio_rx();
        clkrst.hp_rst_en2.clr_reg_rst_en_parlio_rx();
        r.fifo_cfg.set_rx_fifo_srst();
        r.fifo_cfg.clr_rx_fifo_srst();
        dma.clear_interrupt(RxInterrupt::SucEof);
        dma.clear_interrupt(RxInterrupt::ErrEof);
    }
}
