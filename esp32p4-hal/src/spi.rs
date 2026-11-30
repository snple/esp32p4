//! General-purpose SPI (GPSPI2/GPSPI3), master and slave.
//!
//! GP-SPI2 and GP-SPI3 are the two SPI controllers the application can use;
//! SPI0/SPI1 and the PSRAM controllers belong to the flash/PSRAM interface.
//!
//! Two transfer paths are available:
//!
//! - **Byte transfers** ([`Spi2::transfer`] and friends): plain data in one
//!   line mode, with the core filling and draining the controller's 64-byte
//!   buffer (`SPI_W0`..`SPI_W15`). No DMA channel is needed, and the length is
//!   limited to [`MAX_TRANSFER`] per chunk.
//! - **Frames** ([`Frame`], [`Spi2::execute`], [`Spi2::execute_write_dma`] and
//!   [`Spi2::execute_read_dma`]): a command phase, an address phase, dummy
//!   clocks and one data phase, each with its own line count — the shape a
//!   flash-like device expects. CPU frames are limited to [`MAX_TRANSFER`] per
//!   chunk, DMA frames only by the descriptor chain.
//!
//! # Features
//!
//! - Master and slave mode; full duplex over one line pair, half duplex over
//!   one, two, four or eight data lines (GP-SPI3 stops at four)
//! - Clock modes 0-3 (idle level and sample edge), MSB/LSB first
//! - Clock from `XTAL` (40 MHz) through the peripheral's own divider, up to
//!   40 MHz out; every GPIO can be SCK/MOSI/MISO/CS through the GPIO matrix
//! - Hardware chip select with configurable setup and hold time, held across
//!   the 64-byte chunks of one transfer
//! - Slave: full-duplex CPU transactions, plus the half-duplex format where the
//!   master's command byte selects direction and line count
//! - Master DMA in both directions, or one direction at a time in half-duplex
//!   mode (RX-only then gets its clock without a `0xFF` transmit phase)
//!
//! # Pin Mapping
//!
//! The signal indices come from [`crate::gpio::signal`]:
//!
//! | Signal | SPI2 | SPI3 |
//! |--------|------|------|
//! | SCK | `SPI2_CK_PAD_OUT/IN` | `SPI3_CK_PAD_OUT/IN` |
//! | `D0` (MOSI) | `SPI2_D_PAD_OUT/IN` | `SPI3_D_PAD_OUT/IN` |
//! | `D1` (MISO) | `SPI2_Q_PAD_OUT/IN` | `SPI3_QO_PAD_OUT/IN` |
//! | `D2` (WP) | `SPI2_WP_PAD_OUT/IN` | `SPI3_WP_PAD_OUT/IN` |
//! | `D3` (HOLD) | `SPI2_HOLD_PAD_OUT/IN` | `SPI3_HOLD_PAD_OUT/IN` |
//! | `D4`..`D7` | `SPI2_IO4`..`SPI2_IO7` | — |
//! | CS | `SPI2_CS_PAD_OUT/IN` | `SPI3_CS_PAD_OUT/IN` |
//!
//! GP-SPI3 has no IO MUX path, so its pins always go through the matrix.
//!
//! A data line of a half-duplex transfer carries both directions, so its pad's
//! output enable comes from the peripheral (`spi*_pad_oe`): the controller
//! drives it while it shifts a transmit phase and releases it while it samples
//! a receive phase, and the device on the other side drives it then.
//!
//! # Example
//!
//! ```ignore
//! use esp32p4_hal::spi::{Config, DataLines, Frame, LineWidths, Spi2};
//!
//! let spi = Spi2::init(dp.SPI2, &Config::default().frequency(10_000_000), &dp.HP_SYS_CLKRST);
//! spi.set_pins(pins.pin::<20>(), pins.pin::<21>(), pins.pin::<22>());
//! spi.set_cs(pins.pin::<23>());
//!
//! // Serial command and address, four-line data — how a QSPI flash is read.
//! let mut id = [0u8; 3];
//! spi.execute(&mut Frame::read(&mut id).command(0x9f, 8).lines(LineWidths::QUAD));
//! ```
//!
//! # DMA Buffers
//!
//! Buffers handed to the DMA paths have to live in internal SRAM and be word
//! aligned, because GDMA-AXI moves memory in 8-byte bursts. The byte count
//! itself is honoured — a 1001-byte receive left the bytes behind the buffer
//! untouched in the tests — so no slack has to be reserved. Descriptors use the
//! same format and rules as the rest of [`crate::dma`]: one `Descriptor` covers
//! up to 4095 bytes, and the array has to stay put while the transfer runs.
//!
//! # Scope
//!
//! The clock source is `XTAL`; the PLL source would raise the ceiling from 40 to
//! 80 MHz. The master's DDR mode and the slave's continuous transfer stay out:
//! neither has a peer on the chip to run against.

use esp32p4_pac::{HP_SYS_CLKRST, SPI2, SPI3};

use crate::dma::{self, AxiPeripheral, Chain, Descriptor, Owner, ReceiveChannel, TransmitChannel};
use crate::gpio::{InputSignal, OutputSignal, PinOps};
use crate::{cache, delay, spin};

/// Bytes the controller's CPU buffer holds, and therefore the longest single
/// transaction in this driver.
pub const MAX_TRANSFER: usize = 64;

/// Frequency of the clock source the driver programs.
const SOURCE_HZ: u32 = 40_000_000;

/// Largest pre-divider the `SPI_CLKDIV_PRE` field can hold.
const MAX_PRE: u32 = 16;

/// SPI clock mode: the idle level of SCK and the edge data is sampled on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Mode {
    /// CPOL 0, CPHA 0: idle low, sample on the rising edge.
    #[default]
    _0,
    /// CPOL 0, CPHA 1: idle low, sample on the falling edge.
    _1,
    /// CPOL 1, CPHA 0: idle high, sample on the falling edge.
    _2,
    /// CPOL 1, CPHA 1: idle high, sample on the rising edge.
    _3,
}

/// Order in which the bits of each byte leave and enter the shift register.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BitOrder {
    /// Most significant bit first, the SPI default.
    #[default]
    MsbFirst,
    /// Least significant bit first.
    LsbFirst,
}

/// Master configuration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Config {
    /// SCK frequency in Hz. Rounded down to what the divider can produce.
    pub frequency: u32,
    /// Clock mode.
    pub mode: Mode,
    /// Bit order within each byte.
    pub bit_order: BitOrder,
    /// CS setup time in SCK cycles, added to the fixed 1.5 cycle offset.
    /// Zero gives the minimum of 0.5 cycles.
    pub cs_setup: u8,
    /// CS hold time in SCK cycles, added to the fixed 1.5 cycle offset.
    /// Zero gives the minimum of 0.5 cycles.
    pub cs_hold: u8,
    /// Data lines used by the byte-oriented transfers
    /// ([`write`](Spi2::write), [`read`](Spi2::read)).
    ///
    /// [`transfer`](Spi2::transfer) needs [`DataLines::Single`]: it runs both
    /// directions at once, which the shared data lines cannot do.
    pub lines: DataLines,
}

impl Config {
    /// Sets the SCK frequency, in hertz.
    pub const fn frequency(mut self, frequency: u32) -> Self {
        self.frequency = frequency;
        self
    }

    /// Sets the clock mode.
    pub const fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets the bit order.
    pub const fn bit_order(mut self, bit_order: BitOrder) -> Self {
        self.bit_order = bit_order;
        self
    }

    /// Sets the CS setup and hold times, in SCK cycles.
    pub const fn cs_timing(mut self, setup: u8, hold: u8) -> Self {
        self.cs_setup = setup;
        self.cs_hold = hold;
        self
    }

    /// Sets the number of data lines used by byte-oriented transfers.
    pub const fn lines(mut self, lines: DataLines) -> Self {
        self.lines = lines;
        self
    }
}

impl Default for Config {
    /// 1 MHz, mode 0, MSB first, minimum CS timing.
    fn default() -> Self {
        Self {
            frequency: 1_000_000,
            mode: Mode::_0,
            bit_order: BitOrder::MsbFirst,
            cs_setup: 0,
            cs_hold: 0,
            lines: DataLines::Single,
        }
    }
}

/// Slave configuration.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SlaveConfig {
    /// Clock mode; has to match the master's.
    pub mode: Mode,
    /// Bit order within each byte; has to match the master's.
    pub bit_order: BitOrder,
}

impl SlaveConfig {
    /// Sets the clock mode.
    pub const fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }
}

/// How many data lines a phase shifts over.
///
/// The controller spreads the bits of one byte over the lines, most significant
/// first: on four lines `SPI2HD`/`SPI2WP`/`SPI2Q`/`SPI2D` carry bits 7..4 and
/// then 3..0 of every byte (TRM 44.4.4, "GP-SPI 用作主机和从机时的数据位控制").
/// Bytes therefore keep their meaning on the wire, but the phase needs
/// `8 / lines` clocks per byte.
///
/// Several lines are only available in half-duplex mode: the controller cannot
/// receive and transmit over the same lines at once. [`Spi2::read`] uses the
/// receive direction, [`Spi2::write`] the transmit one.
///
/// [`Spi2::read`]: Spi2::read
/// [`Spi2::write`]: Spi2::write
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DataLines {
    /// One line per direction (`MOSI`/`MISO`).
    #[default]
    Single,
    /// Two lines, `D0` and `D1`.
    Dual,
    /// Four lines, `D0`..`D3`; the flash signals `WP` and `HOLD` are data
    /// lines two and three.
    Quad,
    /// Eight lines, `D0`..`D7`; only GP-SPI2 has the extra four.
    Octal,
}

impl DataLines {
    /// Number of data lines, i.e. bits shifted per clock.
    #[inline]
    pub const fn count(self) -> u8 {
        match self {
            Self::Single => 1,
            Self::Dual => 2,
            Self::Quad => 4,
            Self::Octal => 8,
        }
    }
}

/// Line counts of the command, address and data phases of a [`Frame`].
///
/// Real devices mix them: a serial command and address followed by four-line
/// data (`1-1-4`) is the usual way to read a QSPI flash, and QPI uses four
/// lines for all three phases.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LineWidths {
    /// Lines the command phase uses.
    pub command: DataLines,
    /// Lines the address phase uses.
    pub address: DataLines,
    /// Lines the data phase uses.
    pub data: DataLines,
}

impl LineWidths {
    /// Serial command, address and data (`1-1-1`).
    pub const SINGLE: Self = Self {
        command: DataLines::Single,
        address: DataLines::Single,
        data: DataLines::Single,
    };
    /// Serial command and address, two-line data (`1-1-2`).
    pub const DUAL: Self = Self {
        command: DataLines::Single,
        address: DataLines::Single,
        data: DataLines::Dual,
    };
    /// Serial command and address, four-line data (`1-1-4`).
    pub const QUAD: Self = Self {
        command: DataLines::Single,
        address: DataLines::Single,
        data: DataLines::Quad,
    };
    /// Serial command and address, eight-line data (`1-1-8`).
    pub const OCTAL: Self = Self {
        command: DataLines::Single,
        address: DataLines::Single,
        data: DataLines::Octal,
    };
    /// Serial command, four-line address and data (`1-4-4`).
    pub const QUAD_ADDRESS: Self = Self {
        command: DataLines::Single,
        address: DataLines::Quad,
        data: DataLines::Quad,
    };
    /// Four lines for every phase (`4-4-4`, QPI).
    pub const QPI: Self = Self {
        command: DataLines::Quad,
        address: DataLines::Quad,
        data: DataLines::Quad,
    };

    /// Line counts given per phase.
    pub const fn new(command: DataLines, address: DataLines, data: DataLines) -> Self {
        Self {
            command,
            address,
            data,
        }
    }
}

/// A set of pads routed as one, two, four or eight data lines.
///
/// Implemented for a single pin and for tuples of that length, so
/// [`Spi2::set_data_pins`] can take whatever [`Config::lines`] asks for:
///
/// ```ignore
/// spi.set_data_pins(pins.pin::<20>(), (pins.pin::<21>(), pins.pin::<22>()));
/// ```
///
/// [`Config::lines`]: Config::lines
/// [`Spi2::set_data_pins`]: Spi2::set_data_pins
pub trait DataPins {
    /// Routes line `index` to `output` for transmitting and to `input` for
    /// receiving.
    fn route_data_line(&mut self, index: usize, output: OutputSignal, input: InputSignal);

    /// Number of pads in the set.
    fn data_line_count(&self) -> usize;

    /// Routes every line in `pins`, in order, as both an output and an input.
    fn route_data_pins(&mut self, pins: &[(OutputSignal, InputSignal)]) {
        assert_eq!(
            self.data_line_count(),
            pins.len(),
            "the pin set does not match the configured data lines"
        );
        for (index, &(output, input)) in pins.iter().enumerate() {
            self.route_data_line(index, output, input);
        }
    }
}

/// One pad, i.e. a single data line.
impl<P: PinOps> DataPins for P {
    fn route_data_line(&mut self, index: usize, output: OutputSignal, input: InputSignal) {
        assert_eq!(index, 0, "a single pin carries one data line");
        route_bidirectional(self, output, input);
    }

    fn data_line_count(&self) -> usize {
        1
    }
}

/// Routes one pad as a shared data line.
///
/// The pad's output enable comes from the peripheral (`spi*_pad_oe`), so the
/// controller only drives the line while it shifts a transmit phase and leaves
/// it to the device on the other side of the wire for a receive phase.
fn route_bidirectional(pin: &mut impl PinOps, output: OutputSignal, input: InputSignal) {
    pin.route_output_signal_peripheral_enable(output);
    pin.route_input_signal(input);
}

/// Two data lines.
impl<A: PinOps, B: PinOps> DataPins for (A, B) {
    fn route_data_line(&mut self, index: usize, output: OutputSignal, input: InputSignal) {
        match index {
            0 => route_bidirectional(&mut self.0, output, input),
            1 => route_bidirectional(&mut self.1, output, input),
            _ => panic!("the pin set has two data lines"),
        }
    }

    fn data_line_count(&self) -> usize {
        2
    }
}

/// Four data lines.
impl<A: PinOps, B: PinOps, C: PinOps, D: PinOps> DataPins for (A, B, C, D) {
    fn route_data_line(&mut self, index: usize, output: OutputSignal, input: InputSignal) {
        match index {
            0 => route_bidirectional(&mut self.0, output, input),
            1 => route_bidirectional(&mut self.1, output, input),
            2 => route_bidirectional(&mut self.2, output, input),
            3 => route_bidirectional(&mut self.3, output, input),
            _ => panic!("the pin set has four data lines"),
        }
    }

    fn data_line_count(&self) -> usize {
        4
    }
}

/// Eight data lines.
impl<A, B, C, D, E, F, G, H> DataPins for (A, B, C, D, E, F, G, H)
where
    A: PinOps,
    B: PinOps,
    C: PinOps,
    D: PinOps,
    E: PinOps,
    F: PinOps,
    G: PinOps,
    H: PinOps,
{
    fn route_data_line(&mut self, index: usize, output: OutputSignal, input: InputSignal) {
        match index {
            0 => route_bidirectional(&mut self.0, output, input),
            1 => route_bidirectional(&mut self.1, output, input),
            2 => route_bidirectional(&mut self.2, output, input),
            3 => route_bidirectional(&mut self.3, output, input),
            4 => route_bidirectional(&mut self.4, output, input),
            5 => route_bidirectional(&mut self.5, output, input),
            6 => route_bidirectional(&mut self.6, output, input),
            7 => route_bidirectional(&mut self.7, output, input),
            _ => panic!("the pin set has eight data lines"),
        }
    }

    fn data_line_count(&self) -> usize {
        8
    }
}

/// Data phase of a [`Frame`].
pub enum Data<'a> {
    /// The master drives the lines.
    Write(&'a [u8]),
    /// The master samples the lines.
    Read(&'a mut [u8]),
}

impl Data<'_> {
    /// Number of bytes the phase moves.
    #[inline]
    pub fn len(&self) -> usize {
        match self {
            Self::Write(buffer) => buffer.len(),
            Self::Read(buffer) => buffer.len(),
        }
    }

    /// Whether the phase moves no data at all.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One transaction with the phases a flash-like device expects:
/// command, address, dummy clocks and a data phase.
///
/// The phases are optional ([`command`](Self::command) and
/// [`address`](Self::address) with zero bits are skipped), the data phase is
/// either a write or a read — a frame is always half duplex, because the extra
/// data lines are shared by both directions.
///
/// The command and address values are shifted out most significant bit first
/// when the master's [`BitOrder`] is [`MsbFirst`](BitOrder::MsbFirst), which is
/// what devices expect; the bit order applies to all phases.
///
/// ```ignore
/// let mut id = [0u8; 3];
/// spi.execute(
///     &mut Frame::read(&mut id)
///         .command(0x9f, 8)
///         .lines(LineWidths::SINGLE),
/// );
/// ```
pub struct Frame<'a> {
    /// Line counts of the three phases.
    pub line_widths: LineWidths,
    /// Command value; sent as `command_bits` bits.
    pub command: u16,
    /// Command length in bits; zero skips the phase.
    pub command_bits: u8,
    /// Address value; sent as `address_bits` bits.
    pub address: u32,
    /// Address length in bits; zero skips the phase.
    pub address_bits: u8,
    /// Clock cycles between the address and the data phase.
    pub dummy_cycles: u8,
    /// Data phase.
    pub data: Data<'a>,
}

impl<'a> Frame<'a> {
    /// A frame that transmits `data`.
    pub const fn write(data: &'a [u8]) -> Self {
        Self {
            line_widths: LineWidths::SINGLE,
            command: 0,
            command_bits: 0,
            address: 0,
            address_bits: 0,
            dummy_cycles: 0,
            data: Data::Write(data),
        }
    }

    /// A frame that receives into `data`.
    pub const fn read(data: &'a mut [u8]) -> Self {
        Self {
            line_widths: LineWidths::SINGLE,
            command: 0,
            command_bits: 0,
            address: 0,
            address_bits: 0,
            dummy_cycles: 0,
            data: Data::Read(data),
        }
    }

    /// Sets the command phase; `bits` of `value` are sent.
    ///
    /// # Panics
    ///
    /// Panics in the transfer if `bits` is above 16.
    pub const fn command(mut self, value: u16, bits: u8) -> Self {
        self.command = value;
        self.command_bits = bits;
        self
    }

    /// Sets the address phase; `bits` of `value` are sent.
    ///
    /// # Panics
    ///
    /// Panics in the transfer if `bits` is above 32.
    pub const fn address(mut self, value: u32, bits: u8) -> Self {
        self.address = value;
        self.address_bits = bits;
        self
    }

    /// Sets the number of dummy clocks between the address and data phases.
    pub const fn dummy(mut self, cycles: u8) -> Self {
        self.dummy_cycles = cycles;
        self
    }

    /// Sets the line counts of the three phases.
    pub const fn lines(mut self, widths: LineWidths) -> Self {
        self.line_widths = widths;
        self
    }

    /// Number of bytes in the data phase.
    #[inline]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Whether the data phase moves nothing.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

/// One SCK divider: `SOURCE_HZ / (n * pre)`.
#[derive(Clone, Copy, Debug)]
struct Divider {
    pre: u32,
    n: u32,
    /// Actual frequency, in hertz.
    frequency: u32,
}

impl Divider {
    /// Picks the divider pair that lands closest to `hz`.
    ///
    /// `n` has to be at least 2 so the clock has one high and one low phase;
    /// for each `n` the pre-divider is rounded to the nearest value, and the
    /// closest pair wins — the same search the reference driver does.
    fn new(hz: u32) -> Self {
        if hz == 0 || hz >= SOURCE_HZ {
            return Self {
                pre: 1,
                n: 1,
                frequency: SOURCE_HZ,
            };
        }

        let mut best = Self {
            pre: 1,
            n: 2,
            frequency: SOURCE_HZ / 2,
        };
        let mut best_error = u32::MAX;
        for n in 2..=64 {
            let pre = (SOURCE_HZ / n + hz / 2) / hz;
            // The pre-divider field is four bits wide.
            let pre = pre.clamp(1, MAX_PRE);
            let frequency = SOURCE_HZ / (n * pre);
            let error = frequency.abs_diff(hz);
            if error < best_error {
                best_error = error;
                best = Self { pre, n, frequency };
            }
        }
        best
    }
}

/// `SPI_USER.SPI_FWRITE_QUAD` of the eight-line-capable register layout.
///
/// Both instances lay the data-mode bits out the same way; GP-SPI3's block
/// simply leaves the eight-line ones out.
const SPI_FWRITE_QUAD_MASK: u32 = esp32p4_pac::spi2::SpiUser::SPI_FWRITE_QUAD_MASK;
/// `SPI_USER.SPI_FWRITE_DUAL`, see [`SPI_FWRITE_QUAD_MASK`].
const SPI_FWRITE_DUAL_MASK: u32 = esp32p4_pac::spi2::SpiUser::SPI_FWRITE_DUAL_MASK;

/// Reads the data-line mode out of the `SPI_USER` line-mode bits.
///
/// `octal_mask` is the eight-line transmit bit, which GP-SPI3's register block
/// does not have; zero skips it.
fn lines_from_user_bits(user: u32, octal_mask: u32) -> DataLines {
    if octal_mask != 0 && user & octal_mask != 0 {
        DataLines::Octal
    } else if user & SPI_FWRITE_QUAD_MASK != 0 {
        DataLines::Quad
    } else if user & SPI_FWRITE_DUAL_MASK != 0 {
        DataLines::Dual
    } else {
        DataLines::Single
    }
}

/// Waits until `descriptor` is back with software, i.e. the engine stored or
/// sent the buffer it describes.
///
/// The owner bit is the only completion signal that does not depend on which
/// interrupt bit a direction uses, and it is written back by the engine itself.
fn wait_for_descriptor(descriptor: &Descriptor, deadline: u64) -> Result<(), dma::Error> {
    while descriptor.owner() == Owner::Dma {
        if delay::micros() > deadline {
            return Err(dma::Error::Timeout);
        }
        core::hint::spin_loop();
    }
    Ok(())
}

/// Generates a master type from the shared register layout.
macro_rules! impl_spi_master {
    (
        $Name:ident, $PAC:ident, $mod:ident, $NUM:literal,
        clock: $clock:ident, axi: $axi:ident,
        ck_out: $ck_out:ident,
        data: $data:expr,
        octal: [$fcmd_oct:expr, $faddr_oct:expr, $fread_oct:expr, $fwrite_oct:expr $(,)?],
        cs_out: $cs_out:ident
    ) => {
        /// SPI master owning the PAC peripheral.
        pub struct $Name {
            spi: $PAC,
            lines: DataLines,
        }

        impl $Name {
            /// SPI instance number, 2 or 3.
            pub const NUM: u8 = $NUM;

            /// Signals of the data lines, `D0` first.
            ///
            /// GP-SPI3 stops at four lines, so its eight-line mode does not
            /// exist and [`init`](Self::init) rejects it.
            const DATA_SIGNALS: &'static [(OutputSignal, InputSignal)] = $data;

            /// `SPI_CTRL` bits of the eight-line data modes, or zero on an
            /// instance that has no such bits.
            const OCTAL_CTRL: u32 = $fcmd_oct | $faddr_oct | $fread_oct;

            /// `SPI_USER` bits of the eight-line data mode, or zero.
            const OCTAL_USER: u32 = $fwrite_oct;

            /// Takes ownership, enables the clocks and programs `config`.
            ///
            /// # Panics
            ///
            /// Panics if `frequency` is above what the `XTAL` source can drive
            /// (40 MHz), or if `config.lines` asks for more data lines than the
            /// instance has.
            pub fn init(spi: $PAC, config: &Config, clkrst: &HP_SYS_CLKRST) -> Self {
                $clock(clkrst);
                assert!(
                    usize::from(config.lines.count()) <= Self::DATA_SIGNALS.len(),
                    "GP-SPI3 has four data lines; an 8-bit data phase needs GP-SPI2"
                );

                let r = &spi;
                // Everything back to its reset value for the USR machine.
                r.spi_user.write_bits(0);
                r.spi_slave.write_bits(0);
                r.spi_dma_conf.write_bits(0);
                r.spi_user1.write_bits(0);

                let divider = Divider::new(config.frequency);
                assert!(
                    config.frequency <= SOURCE_HZ,
                    "SPI clock above the 40 MHz the XTAL source can drive"
                );
                r.spi_clock.write_bits(0);
                if divider.n == 1 {
                    r.spi_clock.set_spi_clk_equ_sysclk();
                } else {
                    r.spi_clock.write_spi_clkcnt_n(divider.n - 1);
                    // 50 % duty cycle: the high phase is half of the period.
                    r.spi_clock.write_spi_clkcnt_h(divider.n / 2 - 1);
                    r.spi_clock.write_spi_clkcnt_l(divider.n - 1);
                    r.spi_clock.write_spi_clkdiv_pre(divider.pre - 1);
                }

                Self::apply_bit_order(&spi, config.bit_order);

                // CS timing.
                if config.cs_setup > 0 {
                    r.spi_user.set_spi_cs_setup();
                    r.spi_user1
                        .write_spi_cs_setup_time(u32::from(config.cs_setup) - 1);
                }
                if config.cs_hold > 0 {
                    r.spi_user.set_spi_cs_hold();
                    r.spi_user1
                        .write_spi_cs_hold_time(u32::from(config.cs_hold) - 1);
                }
                Self::apply_mode(&spi, config.mode);

                // CS0 and the clock come from the peripheral, active low.
                r.spi_misc.clr_spi_cs0_dis();
                r.spi_misc.write_spi_master_cs_pol(0);
                r.spi_misc.clr_spi_ck_dis();

                Self::apply_line_widths(
                    &spi,
                    LineWidths {
                        command: DataLines::Single,
                        address: DataLines::Single,
                        data: config.lines,
                    },
                );

                Self::apply_config(&spi);
                Self {
                    spi,
                    lines: config.lines,
                }
            }

            /// Obtains a handle without ownership checks.
            ///
            /// # Safety
            ///
            /// [`init`](Self::init) must have run, and the caller must not start
            /// a second transfer on the same instance.
            #[inline]
            pub unsafe fn steal() -> crate::Steal<Self> {
                let spi = unsafe { $PAC::steal() };
                let lines = lines_from_user_bits(spi.spi_user.read_bits(), Self::OCTAL_USER);
                crate::Steal(Self { spi, lines })
            }

            /// The underlying register block.
            #[inline]
            pub fn regs(&self) -> &esp32p4_pac::$mod::RegisterBlock {
                &self.spi
            }

            /// Returns the PAC peripheral.
            #[inline]
            pub fn release(self) -> $PAC {
                self.spi
            }

            /// SCK frequency the divider actually produces, in hertz.
            #[inline]
            pub fn frequency(&self) -> u32 {
                Divider::new(self.programmed_frequency()).frequency
            }

            /// Data lines the byte-oriented transfers use.
            #[inline]
            pub fn lines(&self) -> DataLines {
                self.lines
            }

            /// Switches the clock mode of a configured master.
            pub fn set_mode(&self, mode: Mode) {
                Self::apply_mode(&self.spi, mode);
                Self::apply_config(&self.spi);
            }

            /// Switches the bit order of a configured master.
            pub fn set_bit_order(&self, order: BitOrder) {
                Self::apply_bit_order(&self.spi, order);
                Self::apply_config(&self.spi);
            }

            /// Routes SCK, MOSI and MISO of a full-duplex transfer.
            ///
            /// Pins are ordinary GPIOs; the GPIO matrix carries the signals.
            /// For two or more data lines use [`set_data_pins`](Self::set_data_pins).
            pub fn set_pins<CK: PinOps, MOSI: PinOps, MISO: PinOps>(
                &self,
                mut ck: CK,
                mut mosi: MOSI,
                mut miso: MISO,
            ) {
                ck.route_output_signal(OutputSignal::$ck_out);
                mosi.route_output_signal(Self::DATA_SIGNALS[0].0);
                miso.route_input_signal(Self::DATA_SIGNALS[1].1);
            }

            /// Routes SCK and the data lines of a half-duplex transfer.
            ///
            /// `data` holds [`Config::lines`] pads, `D0` first: a single pin, or
            /// a tuple of two, four or eight. Each pad is routed as an output and
            /// as an input, because the same lines carry both directions.
            ///
            /// # Panics
            ///
            /// Panics if the number of pads does not match [`Config::lines`].
            pub fn set_data_pins<CK: PinOps, D: DataPins>(&self, mut ck: CK, mut data: D) {
                ck.route_output_signal(OutputSignal::$ck_out);
                data.route_data_pins(&Self::DATA_SIGNALS[..usize::from(self.lines.count())]);
            }

            /// Routes the hardware chip select.
            ///
            /// The peripheral drives CS low around every transfer and respects
            /// [`Config::cs_setup`] / [`Config::cs_hold`]; without this call the
            /// CS signal goes nowhere and the device has to be selected
            /// externally.
            pub fn set_cs<CS: PinOps>(&self, mut cs: CS) {
                cs.route_output_signal(OutputSignal::$cs_out);
            }

            /// Full-duplex transfer of `max(tx.len(), rx.len())` bytes.
            ///
            /// Bytes past the end of `tx` are sent as `0xFF`, and bytes past the
            /// end of `rx` are dropped. Returns the number of bytes exchanged,
            /// which is what the caller can rely on in both buffers.
            ///
            /// # Panics
            ///
            /// Panics if [`Config::lines`] is not [`DataLines::Single`]: both
            /// directions share the extra lines, so a multi-line transfer is
            /// either a [`write`](Self::write) or a [`read`](Self::read).
            pub fn transfer(&self, tx: &[u8], rx: &mut [u8]) -> usize {
                assert_eq!(
                    self.lines,
                    DataLines::Single,
                    "a full-duplex transfer has one line per direction"
                );
                let total = tx.len().max(rx.len());
                if total == 0 {
                    return 0;
                }
                self.transfer_chunks(tx, Some(rx));
                total
            }

            /// Sends `tx`, ignoring what comes back.
            ///
            /// With more than one data line this is a half-duplex transmit: the
            /// lines carry `8 / lines` bits per clock and nothing is received.
            pub fn write(&self, tx: &[u8]) {
                if !tx.is_empty() {
                    self.transfer_chunks(tx, None);
                }
            }

            /// Reads `rx` bytes, sending `0xFF` while the device clocks out.
            ///
            /// With more than one data line this is a half-duplex receive: the
            /// controller only shifts the receive phase, so no padding is sent.
            pub fn read(&self, rx: &mut [u8]) {
                if !rx.is_empty() {
                    self.transfer_chunks(&[], Some(rx));
                }
            }

            /// Waits until the controller has finished the current transaction.
            pub fn flush(&self) {
                let r = self.regs();
                spin::spin_wait("SPI transaction", || {
                    r.spi_dma_int_raw.spi_trans_done_int_raw()
                });
            }

            // ================================================================
            // Frame transactions (command, address, dummy, data)
            // ================================================================

            /// Runs `frame` through the 64-byte CPU buffer and returns the
            /// number of bytes in its data phase.
            ///
            /// The command, address and dummy phases run once; longer data is
            /// shifted in 64-byte chunks with CS held low across them. The
            /// receive side of a frame needs word alignment only for the DMA
            /// path, so any slice works here.
            ///
            /// # Panics
            ///
            /// Panics if the command is wider than 16 bits or the address wider
            /// than 32 bits.
            pub fn execute(&self, frame: &mut Frame<'_>) -> usize {
                let total = frame.len();
                let r = self.regs();

                // The CPU path fills and drains the same FIFOs a DMA transfer
                // would, so make sure no DMA path is still attached to them.
                r.spi_dma_conf.clr_spi_dma_tx_ena();
                r.spi_dma_conf.clr_spi_dma_rx_ena();
                // A frame is half duplex: the same lines carry both directions.
                r.spi_user.clr_spi_doutdin();
                r.spi_slave.clr_spi_mst_fd_wait_dma_tx_data();
                match frame.data {
                    Data::Write(_) => {
                        r.spi_user.set_spi_usr_mosi();
                        r.spi_user.clr_spi_usr_miso();
                    }
                    Data::Read(_) => {
                        r.spi_user.clr_spi_usr_mosi();
                        r.spi_user.set_spi_usr_miso();
                    }
                }
                Self::apply_line_widths(&self.spi, frame.line_widths);

                let mut offset = 0;
                loop {
                    let len = (total - offset).min(MAX_TRANSFER);
                    let last = offset + len == total;
                    // Only the first chunk carries the command, address and
                    // dummy phases; the rest is pure data.
                    Self::program_phases(&self.spi, frame, offset == 0);
                    match &mut frame.data {
                        Data::Write(buffer) => {
                            self.run_chunk(Some(&buffer[offset..offset + len]), len, None, !last)
                        }
                        Data::Read(buffer) => self.run_chunk(
                            None,
                            len,
                            Some(&mut buffer[offset..offset + len]),
                            !last,
                        ),
                    }
                    offset += len;
                    if last {
                        break;
                    }
                }
                total
            }

            /// Sends the data phase of a write frame through GDMA-AXI.
            ///
            /// The command, address and dummy phases are programmed once and the
            /// data length is carried by the descriptors, so the size is only
            /// bounded by the chain: one descriptor per 4095 bytes.
            ///
            /// # Panics
            ///
            /// Panics if `frame` does not transmit, or if it carries a command
            /// wider than 16 bits or an address wider than 32 bits.
            pub fn execute_write_dma(
                &self,
                frame: &Frame<'_>,
                dma: &impl TransmitChannel,
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<usize, dma::Error> {
                let Data::Write(tx) = &frame.data else {
                    panic!("execute_write_dma needs a write frame");
                };
                if tx.is_empty() {
                    return Ok(0);
                }
                let chain = Chain::new(descriptors);
                let used = chain.mount_eof(tx.as_ptr() as *mut u8, tx.len())?;

                self.dma_setup(true, false, tx.len() as u32 * 8, Some(frame));
                Self::prepare_tx_dma(dma, AxiPeripheral::$axi);
                cache::writeback(tx.as_ptr().cast(), tx.len());

                let deadline = delay::micros() + timeout_us;
                dma.start_chain(chain.head());

                let result = self
                    .run_dma(deadline)
                    .and_then(|()| wait_for_descriptor(&descriptors[used - 1], deadline));
                if result.is_err() {
                    dma.stop_chain();
                    dma.reset_channel();
                }
                self.end_dma();
                result.map(|()| tx.len())
            }

            /// Clocks the data phase of a read frame in through GDMA-AXI.
            ///
            /// The buffer has to be word aligned; see the
            /// [module docs](self#dma-buffers).
            ///
            /// # Panics
            ///
            /// Panics if `frame` does not receive, or if it carries a command
            /// wider than 16 bits or an address wider than 32 bits.
            pub fn execute_read_dma(
                &self,
                frame: &Frame<'_>,
                dma: &impl ReceiveChannel,
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<usize, dma::Error> {
                let Data::Read(rx) = &frame.data else {
                    panic!("execute_read_dma needs a read frame");
                };
                let len = rx.len();
                if len == 0 {
                    return Ok(0);
                }
                let chain = Chain::new(descriptors);
                let used = chain.mount(rx.as_ptr() as *mut u8, len)?;

                self.dma_setup(false, true, len as u32 * 8, Some(frame));
                Self::prepare_rx_dma(dma, AxiPeripheral::$axi);
                cache::writeback_invalidate(rx.as_ptr().cast(), len);

                let deadline = delay::micros() + timeout_us;
                dma.start_chain(chain.head());

                let result = self
                    .run_dma(deadline)
                    .and_then(|()| wait_for_descriptor(&descriptors[used - 1], deadline));
                if result.is_err() {
                    dma.stop_chain();
                    dma.reset_channel();
                }
                self.end_dma();
                if result.is_ok() {
                    cache::invalidate(rx.as_ptr().cast(), len);
                }
                result.map(|()| len)
            }

            // ================================================================
            // DMA transfers (GDMA-AXI)
            // ================================================================

            /// Full-duplex DMA transfer of `tx.len()` bytes.
            ///
            /// `tx` is clocked out while the master clocks `rx` in, exactly like
            /// [`transfer`](Self::transfer) but without the 64-byte limit: the
            /// descriptors carry the data, and one descriptor covers up to 4095
            /// bytes. `descriptors` is split into a transmit half and a receive
            /// half, so it needs `2 * ceil(tx.len() / 4095)` entries.
            ///
            /// The channels are connected to this SPI instance, and configured
            /// for descriptor write-back, by this call, so they can be handed
            /// over without any preparation. They have to belong to
            /// [`AxiDma`](crate::dma::AxiDma); SPI is not on the AHB controller.
            ///
            /// Returns the number of bytes exchanged. `rx` is invalidated in the
            /// cache after the transfer, so the caller reads what the engine
            /// stored.
            ///
            /// # Errors
            ///
            /// [`dma::Error::NotEnoughDescriptors`] if the array is too small,
            /// the descriptor/FIFO variants if the engine rejects a descriptor,
            /// and [`dma::Error::Timeout`] if the transaction does not finish
            /// within `timeout_us`.
            ///
            /// # Panics
            ///
            /// Panics if the buffers differ in length or
            /// [`Config::lines`] is not [`DataLines::Single`]; use
            /// [`write_dma`](Self::write_dma) or [`read_dma`](Self::read_dma)
            /// for a one-way transfer.
            pub fn transfer_dma(
                &self,
                tx_dma: &impl TransmitChannel,
                rx_dma: &impl ReceiveChannel,
                tx: &[u8],
                rx: &mut [u8],
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<usize, dma::Error> {
                assert_eq!(
                    tx.len(),
                    rx.len(),
                    "a full-duplex DMA transfer needs equally long buffers"
                );
                assert_eq!(
                    self.lines,
                    DataLines::Single,
                    "a full-duplex transfer has one line per direction"
                );
                let len = tx.len();
                if len == 0 {
                    return Ok(0);
                }
                let chunks = len.div_ceil(dma::descriptor::MAX_LEN);
                if descriptors.len() < 2 * chunks {
                    return Err(dma::Error::NotEnoughDescriptors {
                        needed: 2 * chunks,
                        available: descriptors.len(),
                    });
                }

                let (tx_descriptors, rx_descriptors) = descriptors.split_at(chunks);
                let tx_chain = Chain::new(tx_descriptors);
                let rx_chain = Chain::new(rx_descriptors);
                let tx_used = tx_chain.mount_eof(tx.as_ptr() as *mut u8, len)?;
                let rx_used = rx_chain.mount(rx.as_mut_ptr(), len)?;

                self.dma_setup(true, true, len as u32 * 8, None);
                Self::prepare_tx_dma(tx_dma, AxiPeripheral::$axi);
                Self::prepare_rx_dma(rx_dma, AxiPeripheral::$axi);
                cache::writeback(tx.as_ptr().cast(), len);
                cache::writeback_invalidate(rx.as_mut_ptr().cast(), len);

                let deadline = delay::micros() + timeout_us;
                rx_dma.start_chain(rx_chain.head());
                tx_dma.start_chain(tx_chain.head());

                let result = self
                    .run_dma(deadline)
                    .and_then(|()| wait_for_descriptor(&tx_descriptors[tx_used - 1], deadline))
                    .and_then(|()| wait_for_descriptor(&rx_descriptors[rx_used - 1], deadline));
                if result.is_err() {
                    tx_dma.stop_chain();
                    tx_dma.reset_channel();
                    rx_dma.stop_chain();
                    rx_dma.reset_channel();
                }
                self.end_dma();
                if result.is_ok() {
                    cache::invalidate(rx.as_mut_ptr().cast(), len);
                }
                result.map(|()| len)
            }

            /// Sends `tx` through the DMA engine and returns once it is out.
            ///
            /// Half duplex: only the transmit phase runs, so the controller
            /// needs no receive descriptor and the clock stops after
            /// `tx.len()` bytes. `descriptors` needs `ceil(tx.len() / 4095)`
            /// entries.
            ///
            /// # Errors
            ///
            /// See [`transfer_dma`](Self::transfer_dma).
            pub fn write_dma(
                &self,
                dma: &impl TransmitChannel,
                tx: &[u8],
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<(), dma::Error> {
                if tx.is_empty() {
                    return Ok(());
                }
                let chain = Chain::new(descriptors);
                let used = chain.mount_eof(tx.as_ptr() as *mut u8, tx.len())?;

                self.dma_setup(true, false, tx.len() as u32 * 8, None);
                Self::prepare_tx_dma(dma, AxiPeripheral::$axi);
                cache::writeback(tx.as_ptr().cast(), tx.len());

                let deadline = delay::micros() + timeout_us;
                dma.start_chain(chain.head());

                let result = self
                    .run_dma(deadline)
                    .and_then(|()| wait_for_descriptor(&descriptors[used - 1], deadline));
                if result.is_err() {
                    dma.stop_chain();
                    dma.reset_channel();
                }
                self.end_dma();
                result
            }

            /// Clocks `rx.len()` bytes in through the DMA engine.
            ///
            /// Half duplex: only the receive phase runs, so nothing has to be
            /// sent as padding and `descriptors` needs
            /// `ceil(rx.len() / 4095)` entries.
            ///
            /// The buffer has to be word aligned; see the
            /// [module docs](self#dma-buffers).
            ///
            /// # Errors
            ///
            /// See [`transfer_dma`](Self::transfer_dma).
            pub fn read_dma(
                &self,
                dma: &impl ReceiveChannel,
                rx: &mut [u8],
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<(), dma::Error> {
                let len = rx.len();
                if len == 0 {
                    return Ok(());
                }
                let chain = Chain::new(descriptors);
                let used = chain.mount(rx.as_mut_ptr(), len)?;

                self.dma_setup(false, true, len as u32 * 8, None);
                Self::prepare_rx_dma(dma, AxiPeripheral::$axi);
                cache::writeback_invalidate(rx.as_mut_ptr().cast(), len);

                let deadline = delay::micros() + timeout_us;
                dma.start_chain(chain.head());

                let result = self
                    .run_dma(deadline)
                    .and_then(|()| wait_for_descriptor(&descriptors[used - 1], deadline));
                if result.is_err() {
                    dma.stop_chain();
                    dma.reset_channel();
                }
                self.end_dma();
                if result.is_ok() {
                    cache::invalidate(rx.as_mut_ptr().cast(), len);
                }
                result
            }

            /// Programs the controller for one DMA transaction.
            ///
            /// `bits` is the length of the data phase, `tx`/`rx` select the
            /// enabled phases and `frame` adds the command, address and dummy
            /// phases of a frame; without it the transfer is plain data in the
            /// line mode of [`Config::lines`]. The registers are shadowed, so
            /// the caller still has to apply them through
            /// [`apply_config`](Self::apply_config) before starting the
            /// transaction.
            fn dma_setup(&self, tx: bool, rx: bool, bits: u32, frame: Option<&Frame<'_>>) {
                let r = self.regs();
                // A DMA transfer is one transaction: there is no chunk boundary
                // the select line would have to stay low across.
                r.spi_misc.clr_spi_cs_keep_active();

                match frame {
                    Some(frame) => {
                        Self::apply_line_widths(&self.spi, frame.line_widths);
                        Self::program_phases(&self.spi, frame, true);
                        // A frame always runs half duplex: both directions share
                        // the data lines.
                        r.spi_user.clr_spi_doutdin();
                    }
                    None => {
                        Self::apply_line_widths(
                            &self.spi,
                            LineWidths {
                                command: DataLines::Single,
                                address: DataLines::Single,
                                data: self.lines,
                            },
                        );
                        r.spi_user.clr_spi_usr_command();
                        r.spi_user.clr_spi_usr_addr();
                        r.spi_user.clr_spi_usr_dummy();
                        // Full duplex shifts both ways at once. A one-way
                        // transfer has to switch to half duplex: in full duplex
                        // the clock waits for a transmit byte that a
                        // receive-only transfer never provides.
                        if tx && rx {
                            r.spi_user.set_spi_doutdin();
                        } else {
                            r.spi_user.clr_spi_doutdin();
                        }
                    }
                }

                if tx {
                    r.spi_user.set_spi_usr_mosi();
                    // Do not start the clock before the engine delivered the
                    // first byte.
                    r.spi_slave.set_spi_mst_fd_wait_dma_tx_data();
                } else {
                    r.spi_user.clr_spi_usr_mosi();
                    r.spi_slave.clr_spi_mst_fd_wait_dma_tx_data();
                }
                if rx {
                    r.spi_user.set_spi_usr_miso();
                } else {
                    r.spi_user.clr_spi_usr_miso();
                }
                r.spi_ms_dlen.write_spi_ms_data_bitlen(bits - 1);

                // Both DMA FIFOs keep their pointers across transactions.
                r.spi_dma_conf.trigger_spi_dma_afifo_rst();
                r.spi_dma_conf.trigger_spi_rx_afifo_rst();
                // The engine's EOF comes from the end of the transaction, not
                // from a byte counter, and the master never segments.
                r.spi_dma_conf.clr_spi_rx_eof_en();
                r.spi_dma_conf.clr_spi_dma_slv_seg_trans_en();
                if tx {
                    r.spi_dma_conf.set_spi_dma_tx_ena();
                } else {
                    r.spi_dma_conf.clr_spi_dma_tx_ena();
                }
                if rx {
                    r.spi_dma_conf.set_spi_dma_rx_ena();
                } else {
                    r.spi_dma_conf.clr_spi_dma_rx_ena();
                }
                r.spi_dma_int_clr.write_bits(u32::MAX);
            }

            /// Connects and configures a transmit channel for SPI traffic.
            fn prepare_tx_dma(dma: &impl TransmitChannel, peripheral: AxiPeripheral) {
                dma.connect_to(peripheral);
                dma.check_owner(true);
                dma.descriptor_burst(true);
                // Hand each descriptor back once its buffer is out, and report
                // EOF only after the controller shifted the last byte.
                dma.auto_writeback(true);
                dma.eof_till_data_popped(true);
                dma.clear_all_interrupts();
                dma.reset_channel();
            }

            /// Connects and configures a receive channel for SPI traffic.
            fn prepare_rx_dma(dma: &impl ReceiveChannel, peripheral: AxiPeripheral) {
                dma.connect_to(peripheral);
                dma.check_owner(true);
                dma.descriptor_burst(true);
                dma.clear_all_interrupts();
                dma.reset_channel();
            }

            /// Applies the configuration, starts the transaction and waits for
            /// the controller to finish shifting.
            fn run_dma(&self, deadline: u64) -> Result<(), dma::Error> {
                let r = self.regs();
                Self::apply_config(&self.spi);
                r.spi_cmd.set_spi_usr();
                while !r.spi_dma_int_raw.spi_trans_done_int_raw() {
                    if delay::micros() > deadline {
                        return Err(dma::Error::Timeout);
                    }
                    core::hint::spin_loop();
                }
                Ok(())
            }

            /// Disables the DMA paths again, so the next CPU transfer sees an
            /// idle controller.
            fn end_dma(&self) {
                let r = self.regs();
                r.spi_dma_conf.clr_spi_dma_tx_ena();
                r.spi_dma_conf.clr_spi_dma_rx_ena();
                r.spi_dma_int_clr.write_bits(u32::MAX);
            }

            /// Programs the bit order of both directions.
            fn apply_bit_order(spi: &$PAC, order: BitOrder) {
                let bits = match order {
                    BitOrder::MsbFirst => 0,
                    BitOrder::LsbFirst => 1,
                };
                spi.spi_ctrl.write_spi_wr_bit_order(bits);
                spi.spi_ctrl.write_spi_rd_bit_order(bits);
            }

            /// Programs the line counts of the three phases.
            fn apply_line_widths(spi: &$PAC, widths: LineWidths) {
                let ctrl = &spi.spi_ctrl;
                let user = &spi.spi_user;
                ctrl.clr_spi_fcmd_dual();
                ctrl.clr_spi_fcmd_quad();
                ctrl.clr_spi_faddr_dual();
                ctrl.clr_spi_faddr_quad();
                ctrl.clr_spi_fread_dual();
                ctrl.clr_spi_fread_quad();
                user.clr_spi_fwrite_dual();
                user.clr_spi_fwrite_quad();
                // The eight-line bits do not exist in GP-SPI3's register block.
                ctrl.write_bits(ctrl.read_bits() & !Self::OCTAL_CTRL);
                user.write_bits(user.read_bits() & !Self::OCTAL_USER);

                match widths.command {
                    DataLines::Single => {}
                    DataLines::Dual => ctrl.set_spi_fcmd_dual(),
                    DataLines::Quad => ctrl.set_spi_fcmd_quad(),
                    DataLines::Octal => ctrl.write_bits(ctrl.read_bits() | $fcmd_oct),
                }
                match widths.address {
                    DataLines::Single => {}
                    DataLines::Dual => ctrl.set_spi_faddr_dual(),
                    DataLines::Quad => ctrl.set_spi_faddr_quad(),
                    DataLines::Octal => ctrl.write_bits(ctrl.read_bits() | $faddr_oct),
                }
                match widths.data {
                    DataLines::Single => {}
                    DataLines::Dual => {
                        ctrl.set_spi_fread_dual();
                        user.set_spi_fwrite_dual();
                    }
                    DataLines::Quad => {
                        ctrl.set_spi_fread_quad();
                        user.set_spi_fwrite_quad();
                    }
                    DataLines::Octal => {
                        ctrl.write_bits(ctrl.read_bits() | $fread_oct);
                        user.write_bits(user.read_bits() | $fwrite_oct);
                    }
                }
            }

            /// Programs the command, address and dummy phases of `frame`.
            ///
            /// `enabled` is false for the data-only chunks that follow the first
            /// one of a long frame.
            ///
            /// # Panics
            ///
            /// Panics if the command is wider than 16 bits or the address wider
            /// than 32 bits.
            fn program_phases(spi: &$PAC, frame: &Frame<'_>, enabled: bool) {
                let r = &spi.spi_user;
                if !enabled {
                    r.clr_spi_usr_command();
                    r.clr_spi_usr_addr();
                    r.clr_spi_usr_dummy();
                    return;
                }
                let lsb_first = spi.spi_ctrl.spi_wr_bit_order() & 1 != 0;

                if frame.command_bits > 0 {
                    assert!(
                        frame.command_bits <= 16,
                        "a command phase carries at most 16 bits"
                    );
                    r.set_spi_usr_command();
                    spi.spi_user2
                        .write_spi_usr_command_bitlen(u32::from(frame.command_bits) - 1);
                    // The register takes the value left-aligned so the hardware
                    // shifts out its most significant bit first.
                    let value = if lsb_first {
                        u32::from(frame.command)
                    } else {
                        (u32::from(frame.command) << (32 - u32::from(frame.command_bits)))
                            .swap_bytes()
                    };
                    spi.spi_user2.write_spi_usr_command_value(value);
                } else {
                    r.clr_spi_usr_command();
                }

                if frame.address_bits > 0 {
                    assert!(
                        frame.address_bits <= 32,
                        "an address phase carries at most 32 bits"
                    );
                    r.set_spi_usr_addr();
                    spi.spi_user1
                        .write_spi_usr_addr_bitlen(u32::from(frame.address_bits) - 1);
                    let value = if lsb_first {
                        frame.address.swap_bytes()
                    } else {
                        frame.address << (32 - u32::from(frame.address_bits))
                    };
                    spi.spi_addr.write_bits(value);
                } else {
                    r.clr_spi_usr_addr();
                }

                if frame.dummy_cycles > 0 {
                    r.set_spi_usr_dummy();
                    spi.spi_user1
                        .write_spi_usr_dummy_cyclelen(u32::from(frame.dummy_cycles) - 1);
                } else {
                    r.clr_spi_usr_dummy();
                }
            }

            /// Programs the clock mode.
            fn apply_mode(spi: &$PAC, mode: Mode) {
                match mode {
                    Mode::_0 => {
                        spi.spi_misc.clr_spi_ck_idle_edge();
                        spi.spi_user.clr_spi_ck_out_edge();
                    }
                    Mode::_1 => {
                        spi.spi_misc.clr_spi_ck_idle_edge();
                        spi.spi_user.set_spi_ck_out_edge();
                    }
                    Mode::_2 => {
                        spi.spi_misc.set_spi_ck_idle_edge();
                        spi.spi_user.set_spi_ck_out_edge();
                    }
                    Mode::_3 => {
                        spi.spi_misc.set_spi_ck_idle_edge();
                        spi.spi_user.clr_spi_ck_out_edge();
                    }
                }
            }

            /// Frequency the divider was programmed with, read back from the
            /// register so [`frequency`](Self::frequency) needs no stored state.
            fn programmed_frequency(&self) -> u32 {
                let r = self.regs();
                if r.spi_clock.spi_clk_equ_sysclk() {
                    return SOURCE_HZ;
                }
                let n = r.spi_clock.spi_clkcnt_n() + 1;
                let pre = r.spi_clock.spi_clkdiv_pre() + 1;
                SOURCE_HZ / (n * pre)
            }

            /// Pushes the shadowed configuration into the SPI clock domain.
            fn apply_config(spi: &$PAC) {
                spi.spi_cmd.trigger_spi_update();
                spin::spin_wait("SPI register update", || {
                    spi.spi_cmd.read_bits() & esp32p4_pac::$mod::SpiCmd::SPI_UPDATE_MASK == 0
                });
            }

            /// Runs one transaction out of the 64-byte CPU buffer.
            ///
            /// The phase registers have to be programmed already. `tx` fills the
            /// transmit buffer (`0xFF` past its end), `rx` receives the bytes the
            /// controller shifted in, and `keep_cs` holds the select line for the
            /// next chunk.
            fn run_chunk(
                &self,
                tx: Option<&[u8]>,
                len: usize,
                rx: Option<&mut [u8]>,
                keep_cs: bool,
            ) {
                let r = self.regs();

                // The data buffer sits behind a pair of CPU FIFOs whose pointers
                // persist across transactions; both have to be reset or the next
                // transfer reads and writes the wrong slots (TRM 46.5.6,
                // `SPI_BUF_AFIFO_RST`/`SPI_RX_AFIFO_RST`).
                r.spi_dma_conf.trigger_spi_buf_afifo_rst();
                for index in 0..len {
                    let byte = tx.and_then(|tx| tx.get(index).copied()).unwrap_or(0xff);
                    self.write_byte(index, byte);
                }
                r.spi_dma_conf.trigger_spi_rx_afifo_rst();
                r.spi_ms_dlen
                    .write_spi_ms_data_bitlen((len as u32 * 8).saturating_sub(1));

                // CS stays low over the chunk boundaries of one transfer.
                if keep_cs {
                    r.spi_misc.set_spi_cs_keep_active();
                } else {
                    r.spi_misc.clr_spi_cs_keep_active();
                }

                Self::apply_config(&self.spi);
                r.spi_dma_int_clr.trigger_spi_trans_done_int_clr();
                r.spi_cmd.set_spi_usr();
                spin::spin_wait("SPI transaction", || {
                    r.spi_dma_int_raw.spi_trans_done_int_raw()
                });

                if let Some(rx) = rx {
                    for (index, byte) in rx.iter_mut().enumerate().take(len) {
                        *byte = self.read_byte(index);
                    }
                }
                r.spi_misc.clr_spi_cs_keep_active();
            }

            /// Runs the byte-oriented transfer in 64-byte chunks, holding CS
            /// between them.
            fn transfer_chunks(&self, tx: &[u8], rx: Option<&mut [u8]>) {
                let total = match &rx {
                    Some(rx) => tx.len().max(rx.len()),
                    None => tx.len(),
                };
                let read = rx.is_some();
                let r = self.regs();

                // The CPU path fills and drains the same FIFOs a DMA transfer
                // would, so make sure no DMA path is still attached to them.
                r.spi_dma_conf.clr_spi_dma_tx_ena();
                r.spi_dma_conf.clr_spi_dma_rx_ena();
                r.spi_user.clr_spi_usr_command();
                r.spi_user.clr_spi_usr_addr();
                r.spi_user.clr_spi_usr_dummy();
                Self::apply_line_widths(
                    &self.spi,
                    LineWidths {
                        command: DataLines::Single,
                        address: DataLines::Single,
                        data: self.lines,
                    },
                );

                if self.lines == DataLines::Single {
                    // Full duplex: both data lines are active and the transmit
                    // phase also clocks a receive-only transfer (the `0xFF`
                    // padding).
                    r.spi_user.set_spi_doutdin();
                    r.spi_user.set_spi_usr_mosi();
                    r.spi_slave.set_spi_mst_fd_wait_dma_tx_data();
                } else {
                    // The extra lines are shared, so only one direction runs.
                    r.spi_user.clr_spi_doutdin();
                    if tx.is_empty() {
                        r.spi_user.clr_spi_usr_mosi();
                    } else {
                        r.spi_user.set_spi_usr_mosi();
                    }
                }
                if read {
                    r.spi_user.set_spi_usr_miso();
                } else {
                    r.spi_user.clr_spi_usr_miso();
                }

                let mut rx = rx;
                let mut offset = 0;
                while offset < total {
                    let len = (total - offset).min(MAX_TRANSFER);
                    let last = offset + len == total;
                    let tx_chunk = &tx[offset.min(tx.len())..(offset + len).min(tx.len())];
                    let rx_len = rx.as_ref().map_or(0, |rx| rx.len());
                    let rx_start = offset.min(rx_len);
                    let rx_end = (offset + len).min(rx_len);
                    let rx_chunk = rx.as_deref_mut().map(|rx| &mut rx[rx_start..rx_end]);
                    self.run_chunk(Some(tx_chunk), len, rx_chunk, !last);
                    offset += len;
                }
            }

            /// Reads one byte out of the controller's data buffer.
            fn read_byte(&self, index: usize) -> u8 {
                (self.read_word(index / 4) >> (8 * (index % 4))) as u8
            }

            /// Writes one byte into the controller's data buffer.
            fn write_byte(&self, index: usize, byte: u8) {
                let shift = 8 * (index % 4);
                let word = self.read_word(index / 4);
                self.write_word(
                    index / 4,
                    (word & !(0xffu32 << shift)) | (u32::from(byte) << shift),
                );
            }

            fn read_word(&self, index: usize) -> u32 {
                // SAFETY: `SPI_W0`..`SPI_W15` are the 16 consecutive words of the
                // data buffer (TRM 46.5.6); the index stays inside it.
                unsafe { core::ptr::read_volatile(self.word_ptr(index)) }
            }

            fn write_word(&self, index: usize, value: u32) {
                // SAFETY: see `read_word`.
                unsafe { core::ptr::write_volatile(self.word_ptr(index) as *mut u32, value) }
            }

            fn word_ptr(&self, index: usize) -> *const u32 {
                debug_assert!(index < MAX_TRANSFER / 4);
                // SAFETY: the peripheral is map'd for the program's lifetime.
                unsafe { (core::ptr::addr_of!(self.regs().spi_w0) as *const u32).add(index) }
            }
        }
    };
}

/// Enables the bus, APB and functional clocks of GP-SPI2.
fn clock_spi2(clkrst: &HP_SYS_CLKRST) {
    clkrst.soc_clk_ctrl1.set_reg_gpspi2_sys_clk_en();
    clkrst.soc_clk_ctrl2.set_reg_gpspi2_apb_clk_en();
    clkrst.hp_rst_en2.set_reg_rst_en_spi2();
    clkrst.hp_rst_en2.clr_reg_rst_en_spi2();
    // XTAL into the peripheral, no pre-division.
    clkrst.peri_clk_ctrl116.write_reg_gpspi2_clk_src_sel(0);
    clkrst.peri_clk_ctrl116.write_reg_gpspi2_hs_clk_div_num(0);
    clkrst.peri_clk_ctrl116.write_reg_gpspi2_mst_clk_div_num(0);
    clkrst.peri_clk_ctrl116.set_reg_gpspi2_hs_clk_en();
    clkrst.peri_clk_ctrl116.set_reg_gpspi2_mst_clk_en();
}

/// Enables the bus, APB and functional clocks of GP-SPI3.
fn clock_spi3(clkrst: &HP_SYS_CLKRST) {
    clkrst.soc_clk_ctrl1.set_reg_gpspi3_sys_clk_en();
    clkrst.soc_clk_ctrl2.set_reg_gpspi3_apb_clk_en();
    clkrst.hp_rst_en2.set_reg_rst_en_spi3();
    clkrst.hp_rst_en2.clr_reg_rst_en_spi3();
    clkrst.peri_clk_ctrl116.write_reg_gpspi3_clk_src_sel(0);
    clkrst.peri_clk_ctrl117.write_reg_gpspi3_mst_clk_div_num(0);
    clkrst.peri_clk_ctrl117.write_reg_gpspi3_hs_clk_div_num(0);
    clkrst.peri_clk_ctrl116.set_reg_gpspi3_hs_clk_en();
    clkrst.peri_clk_ctrl117.set_reg_gpspi3_mst_clk_en();
}

impl_spi_master!(
    Spi2,
    SPI2,
    spi2,
    2,
    clock: clock_spi2, axi: Spi2,
    ck_out: SPI2_CK_PAD_OUT,
    data: &[
        (OutputSignal::SPI2_D_PAD_OUT, InputSignal::SPI2_D_PAD_IN),
        (OutputSignal::SPI2_Q_PAD_OUT, InputSignal::SPI2_Q_PAD_IN),
        (OutputSignal::SPI2_WP_PAD_OUT, InputSignal::SPI2_WP_PAD_IN),
        (OutputSignal::SPI2_HOLD_PAD_OUT, InputSignal::SPI2_HOLD_PAD_IN),
        (OutputSignal::SPI2_IO4_PAD_OUT, InputSignal::SPI2_IO4_PAD_IN),
        (OutputSignal::SPI2_IO5_PAD_OUT, InputSignal::SPI2_IO5_PAD_IN),
        (OutputSignal::SPI2_IO6_PAD_OUT, InputSignal::SPI2_IO6_PAD_IN),
        (OutputSignal::SPI2_IO7_PAD_OUT, InputSignal::SPI2_IO7_PAD_IN),
    ],
    octal: [
        esp32p4_pac::spi2::SpiCtrl::SPI_FCMD_OCT_MASK,
        esp32p4_pac::spi2::SpiCtrl::SPI_FADDR_OCT_MASK,
        esp32p4_pac::spi2::SpiCtrl::SPI_FREAD_OCT_MASK,
        esp32p4_pac::spi2::SpiUser::SPI_FWRITE_OCT_MASK,
    ],
    cs_out: SPI2_CS_PAD_OUT
);

impl_spi_master!(
    Spi3,
    SPI3,
    spi3,
    3,
    clock: clock_spi3, axi: Spi3,
    ck_out: SPI3_CK_PAD_OUT,
    data: &[
        (OutputSignal::SPI3_D_PAD_OUT, InputSignal::SPI3_D_PAD_IN),
        (OutputSignal::SPI3_QO_PAD_OUT, InputSignal::SPI3_Q_PAD_IN),
        (OutputSignal::SPI3_WP_PAD_OUT, InputSignal::SPI3_WP_PAD_IN),
        (OutputSignal::SPI3_HOLD_PAD_OUT, InputSignal::SPI3_HOLD_PAD_IN),
    ],
    // GP-SPI3 has four data lines, so its register block has no octal bits.
    octal: [0, 0, 0, 0],
    cs_out: SPI3_CS_PAD_OUT
);

/// Generates a slave type from the shared register layout.
macro_rules! impl_spi_slave {
    (
        $Name:ident, $PAC:ident, $mod:ident, $NUM:literal,
        clock: $clock:ident,
        ck_in: $ck_in:ident, mosi_in: $mosi_in:ident, miso_out: $miso_out:ident, cs_in: $cs_in:ident
    ) => {
        /// SPI slave owning the PAC peripheral.
        pub struct $Name {
            spi: $PAC,
        }

        impl $Name {
            /// SPI instance number, 2 or 3.
            pub const NUM: u8 = $NUM;

            /// Takes ownership, enables the clocks and configures slave mode.
            ///
            /// Slave mode takes SCK from the master, so only the bus and
            /// register clocks are enabled here.
            pub fn init(spi: $PAC, config: &SlaveConfig, clkrst: &HP_SYS_CLKRST) -> Self {
                $clock(clkrst);

                let r = &spi;
                r.spi_clock.write_bits(0);
                r.spi_user.write_bits(0);
                r.spi_ctrl.write_bits(0);

                // Full duplex: both data lines are active for the whole
                // transaction, and the master decides how long it runs.
                r.spi_user.set_spi_doutdin();
                r.spi_slave.set_mode();
                r.spi_slave.trigger_spi_soft_reset();

                match config.bit_order {
                    BitOrder::MsbFirst => {
                        r.spi_ctrl.write_spi_rd_bit_order(0);
                        r.spi_ctrl.write_spi_wr_bit_order(0);
                    }
                    BitOrder::LsbFirst => {
                        r.spi_ctrl.write_spi_rd_bit_order(1);
                        r.spi_ctrl.write_spi_wr_bit_order(1);
                    }
                }
                Self::apply_mode(&spi, config.mode);

                // One transaction at a time: no segmented DMA transfer, and the
                // receive link may end before the bit counter is reached.
                r.spi_dma_conf.clr_spi_rx_eof_en();
                r.spi_dma_conf.clr_spi_dma_slv_seg_trans_en();
                r.spi_slave.clr_spi_rsck_data_out();

                Self { spi }
            }

            /// Obtains a handle without ownership checks.
            ///
            /// # Safety
            ///
            /// [`init`](Self::init) must have run, and the caller must not start
            /// a second transaction on the same instance.
            #[inline]
            pub unsafe fn steal() -> crate::Steal<Self> {
                crate::Steal(Self {
                    spi: unsafe { $PAC::steal() },
                })
            }

            /// The underlying register block.
            #[inline]
            pub fn regs(&self) -> &esp32p4_pac::$mod::RegisterBlock {
                &self.spi
            }

            /// Returns the PAC peripheral.
            #[inline]
            pub fn release(self) -> $PAC {
                self.spi
            }

            /// Switches the clock mode of a configured slave.
            ///
            /// Resets the shift logic, so do it between transactions.
            pub fn set_mode(&self, mode: Mode) {
                Self::apply_mode(&self.spi, mode);
                self.regs().spi_slave.trigger_spi_soft_reset();
            }

            /// Routes SCK, MOSI, MISO and CS from the master.
            ///
            /// The CS pad gets a pull-up so a floating select line reads as
            /// "not selected".
            pub fn set_pins<CK: PinOps, MOSI: PinOps, MISO: PinOps, CS: PinOps>(
                &self,
                mut ck: CK,
                mut mosi: MOSI,
                mut miso: MISO,
                mut cs: CS,
            ) {
                ck.route_input_signal(InputSignal::$ck_in);
                mosi.route_input_signal(InputSignal::$mosi_in);
                miso.route_output_signal(OutputSignal::$miso_out);
                cs.route_input_signal(InputSignal::$cs_in);
                cs.set_pull_up_enabled(true);
            }

            /// Arms one transaction: `tx` is clocked out while the master
            /// clocks, and whatever the master sends is collected by
            /// [`finish`](Self::finish).
            ///
            /// Bytes past the end of `tx` are sent as `0xFF`. A CPU-driven
            /// transaction carries at most [`MAX_TRANSFER`] bytes.
            ///
            /// # Panics
            ///
            /// Panics if `tx` is empty or longer than [`MAX_TRANSFER`].
            pub fn start(&self, tx: &[u8]) {
                assert!(!tx.is_empty(), "an SPI slave transaction needs data");
                assert!(
                    tx.len() <= MAX_TRANSFER,
                    "a CPU-driven slave transaction holds at most {MAX_TRANSFER} bytes"
                );

                let r = self.regs();
                // Both data lines are active for the whole transaction: the
                // master decides when it starts and how long it runs.
                r.spi_user.set_spi_usr_mosi();
                r.spi_user.set_spi_usr_miso();
                for (index, byte) in tx.iter().enumerate() {
                    self.write_byte(index, *byte);
                }
                // The buffer's FIFO pointers survive a transaction, so they have
                // to be rewound before each one (same as the master).
                r.spi_dma_conf.trigger_spi_buf_afifo_rst();
                r.spi_dma_conf.trigger_spi_rx_afifo_rst();
                r.spi_ms_dlen
                    .write_spi_ms_data_bitlen(tx.len() as u32 * 8 - 1);
                r.spi_dma_int_clr.trigger_spi_trans_done_int_clr();
                r.spi_cmd.set_spi_usr();
            }

            /// Waits for the armed transaction to finish and returns how many
            /// bytes the master clocked in.
            ///
            /// `rx` keeps its contents past the returned count; the length comes
            /// from the controller's bit counter, so it is the master's decision,
            /// not a slice length.
            ///
            /// # Panics
            ///
            /// Panics if no master starts a transaction before the spin bound
            /// expires.
            pub fn finish(&self, rx: &mut [u8]) -> usize {
                let r = self.regs();
                // The master may take a while to show up; give it an order of
                // magnitude more polling than a peripheral handshake needs.
                spin::spin_wait_max(16 * spin::SPIN_TIMEOUT, "SPI slave transaction", || {
                    r.spi_dma_int_raw.spi_trans_done_int_raw()
                });

                let bits = r.spi_slave1.spi_slv_data_bitlen();
                let received = (bits as usize / 8).min(rx.len());
                for (index, byte) in rx.iter_mut().enumerate().take(received) {
                    *byte = self.read_byte(index);
                }
                received
            }

            /// [`start`](Self::start) followed by [`finish`](Self::finish).
            ///
            /// Only useful when the master is already clocking, or when the
            /// caller drives the master from another context; otherwise arm the
            /// transaction with `start` first and collect it after the master
            /// ran.
            ///
            /// # Panics
            ///
            /// See [`start`](Self::start) and [`finish`](Self::finish).
            pub fn transfer(&self, tx: &[u8], rx: &mut [u8]) -> usize {
                self.start(tx);
                self.finish(rx)
            }

            /// Programs the clock mode.
            fn apply_mode(spi: &$PAC, mode: Mode) {
                match mode {
                    Mode::_0 => {
                        spi.spi_misc.clr_spi_ck_idle_edge();
                        spi.spi_user.clr_spi_rsck_i_edge();
                        spi.spi_user.clr_spi_tsck_i_edge();
                        spi.spi_slave.clr_spi_clk_mode_13();
                    }
                    Mode::_1 => {
                        spi.spi_misc.clr_spi_ck_idle_edge();
                        spi.spi_user.set_spi_rsck_i_edge();
                        spi.spi_user.set_spi_tsck_i_edge();
                        spi.spi_slave.set_spi_clk_mode_13();
                    }
                    Mode::_2 => {
                        spi.spi_misc.set_spi_ck_idle_edge();
                        spi.spi_user.set_spi_rsck_i_edge();
                        spi.spi_user.set_spi_tsck_i_edge();
                        spi.spi_slave.clr_spi_clk_mode_13();
                    }
                    Mode::_3 => {
                        spi.spi_misc.set_spi_ck_idle_edge();
                        spi.spi_user.clr_spi_rsck_i_edge();
                        spi.spi_user.clr_spi_tsck_i_edge();
                        spi.spi_slave.set_spi_clk_mode_13();
                    }
                }
            }

            /// Reads one byte out of the controller's data buffer.
            fn read_byte(&self, index: usize) -> u8 {
                (self.read_word(index / 4) >> (8 * (index % 4))) as u8
            }

            /// Writes one byte into the controller's data buffer.
            fn write_byte(&self, index: usize, byte: u8) {
                let shift = 8 * (index % 4);
                let word = self.read_word(index / 4);
                self.write_word(
                    index / 4,
                    (word & !(0xffu32 << shift)) | (u32::from(byte) << shift),
                );
            }

            fn read_word(&self, index: usize) -> u32 {
                // SAFETY: `SPI_W0`..`SPI_W15` are the 16 consecutive words of the
                // data buffer (TRM 46.5.6); the index stays inside it.
                unsafe { core::ptr::read_volatile(self.word_ptr(index)) }
            }

            fn write_word(&self, index: usize, value: u32) {
                // SAFETY: see `read_word`.
                unsafe { core::ptr::write_volatile(self.word_ptr(index) as *mut u32, value) }
            }

            fn word_ptr(&self, index: usize) -> *const u32 {
                debug_assert!(index < MAX_TRANSFER / 4);
                // SAFETY: the peripheral is mapped for the program's lifetime.
                unsafe { (core::ptr::addr_of!(self.regs().spi_w0) as *const u32).add(index) }
            }
        }
    };
}

impl_spi_slave!(
    SpiSlave2,
    SPI2,
    spi2,
    2,
    clock: clock_spi2,
    ck_in: SPI2_CK_PAD_IN,
    mosi_in: SPI2_D_PAD_IN,
    miso_out: SPI2_Q_PAD_OUT,
    cs_in: SPI2_CS_PAD_IN
);

impl_spi_slave!(
    SpiSlave3,
    SPI3,
    spi3,
    3,
    clock: clock_spi3,
    ck_in: SPI3_CK_PAD_IN,
    mosi_in: SPI3_D_PAD_IN,
    miso_out: SPI3_QO_PAD_OUT,
    cs_in: SPI3_CS_PAD_IN
);

// ============================================================================
// Half-duplex slave (command, address, dummy, data)
// ============================================================================

/// Configuration of a half-duplex slave.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct HdConfig {
    /// Clock mode; has to match the master's.
    pub mode: Mode,
    /// Bit order within each byte; has to match the master's.
    pub bit_order: BitOrder,
    /// Data lines the slave is wired for, i.e. how many pads
    /// [`set_pins`](SpiSlaveHd2::set_pins) expects.
    ///
    /// The line count of a transaction is not configured here: the master
    /// selects it with the command byte (TRM 44.10.2).
    pub lines: DataLines,
}

impl HdConfig {
    /// Sets the clock mode.
    pub const fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets the number of wired data lines.
    pub const fn lines(mut self, lines: DataLines) -> Self {
        self.lines = lines;
        self
    }
}

/// Generates a half-duplex slave type from the shared register layout.
macro_rules! impl_spi_slave_hd {
    (
        $Name:ident, $PAC:ident, $mod:ident, $NUM:literal,
        clock: $clock:ident, axi: $axi:ident,
        ck_in: $ck_in:ident,
        data: $data:expr,
        cs_in: $cs_in:ident
    ) => {
        /// SPI half-duplex slave owning the PAC peripheral.
        ///
        /// The master opens every transaction with a command byte, an address
        /// byte, eight dummy clocks and then the data phase, whose line count
        /// the command byte selects (TRM 44.10.2):
        ///
        /// | Command | Direction | Data lines |
        /// |---------|-----------|------------|
        /// | `0x01` | master → slave (shared buffer) | 1 |
        /// | `0x11` | master → slave (shared buffer) | 2 |
        /// | `0x21` | master → slave (shared buffer) | 4 |
        /// | `0x02` | slave → master (shared buffer) | 1 |
        /// | `0x12` | slave → master (shared buffer) | 2 |
        /// | `0x22` | slave → master (shared buffer) | 4 |
        ///
        /// The buffer commands move at most 64 bytes and address the shared
        /// `SPI_W0`..`SPI_W15` registers, so a transfer of `n` bytes at address
        /// `a` occupies `SPI_W` words `a`..`a + n`. The `*_DMA` command variants
        /// and the QPI (4-bit command) modes are not implemented.
        pub struct $Name {
            spi: $PAC,
            lines: DataLines,
        }

        impl $Name {
            /// SPI instance number, 2 or 3.
            pub const NUM: u8 = $NUM;

            /// Signals of the data lines, `D0` first.
            const DATA_SIGNALS: &'static [(OutputSignal, InputSignal)] = $data;

            /// Takes ownership, enables the clocks and switches to the
            /// half-duplex format.
            ///
            /// # Panics
            ///
            /// Panics if `config.lines` asks for more than the four data lines a
            /// slave has.
            pub fn init(spi: $PAC, config: &HdConfig, clkrst: &HP_SYS_CLKRST) -> Self {
                $clock(clkrst);
                assert!(
                    usize::from(config.lines.count()) <= Self::DATA_SIGNALS.len(),
                    "a half-duplex slave has at most four data lines"
                );

                let r = &spi;
                r.spi_clock.write_bits(0);
                r.spi_user.write_bits(0);
                r.spi_ctrl.write_bits(0);

                // Half duplex: the command phase tells the slave the direction,
                // and the data lines are shared between both of them.
                r.spi_user.clr_spi_doutdin();
                r.spi_slave.set_mode();
                r.spi_slave.trigger_spi_soft_reset();
                r.spi_slave.clr_spi_rsck_data_out();

                // CMD and ADDR are one byte each, DUMMY is eight clocks.
                r.spi_user.set_spi_usr_command();
                r.spi_user.set_spi_usr_addr();
                r.spi_user.set_spi_usr_dummy();
                r.spi_user2.write_spi_usr_command_bitlen(7);
                r.spi_user1.write_spi_usr_addr_bitlen(7);
                r.spi_user1.write_spi_usr_dummy_cyclelen(7);

                // Record the bit count of every transaction kind.
                r.spi_slave.set_spi_slv_wrbuf_bitlen_en();
                r.spi_slave.set_spi_slv_rdbuf_bitlen_en();
                r.spi_slave.set_spi_slv_wrdma_bitlen_en();
                r.spi_slave.set_spi_slv_rddma_bitlen_en();

                match config.bit_order {
                    BitOrder::MsbFirst => {
                        r.spi_ctrl.write_spi_rd_bit_order(0);
                        r.spi_ctrl.write_spi_wr_bit_order(0);
                    }
                    BitOrder::LsbFirst => {
                        r.spi_ctrl.write_spi_rd_bit_order(1);
                        r.spi_ctrl.write_spi_wr_bit_order(1);
                    }
                }
                Self::apply_mode(&spi, config.mode);

                // One transaction at a time: no slave continuous mode, no
                // receive end-of-file from a byte counter.
                r.spi_dma_conf.clr_spi_rx_eof_en();
                r.spi_dma_conf.clr_spi_dma_slv_seg_trans_en();

                Self {
                    spi,
                    lines: config.lines,
                }
            }

            /// Obtains a handle without ownership checks.
            ///
            /// # Safety
            ///
            /// [`init`](Self::init) must have run, and the caller must not start
            /// a second transaction on the same instance.
            #[inline]
            pub unsafe fn steal() -> crate::Steal<Self> {
                let spi = unsafe { $PAC::steal() };
                crate::Steal(Self {
                    spi,
                    lines: DataLines::Quad,
                })
            }

            /// The underlying register block.
            #[inline]
            pub fn regs(&self) -> &esp32p4_pac::$mod::RegisterBlock {
                &self.spi
            }

            /// Returns the PAC peripheral.
            #[inline]
            pub fn release(self) -> $PAC {
                self.spi
            }

            /// Routes SCK, the data lines and CS.
            ///
            /// `data` holds [`HdConfig::lines`] pads, `D0` first. Each pad is
            /// routed as an input and as an output: the slave drives the lines
            /// for a read command and samples them for a write.
            ///
            /// # Panics
            ///
            /// Panics if the number of pads does not match [`HdConfig::lines`].
            pub fn set_pins<CK: PinOps, D: DataPins, CS: PinOps>(
                &self,
                mut ck: CK,
                mut data: D,
                mut cs: CS,
            ) {
                ck.route_input_signal(InputSignal::$ck_in);
                data.route_data_pins(&Self::DATA_SIGNALS[..usize::from(self.lines.count())]);
                cs.route_input_signal(InputSignal::$cs_in);
                cs.set_pull_up_enabled(true);
            }

            /// The command byte of the last transaction.
            #[inline]
            pub fn last_command(&self) -> u8 {
                self.regs().spi_slave1.spi_slv_last_command() as u8
            }

            /// The address byte of the last transaction.
            #[inline]
            pub fn last_address(&self) -> u8 {
                self.regs().spi_slave1.spi_slv_last_addr() as u8
            }

            /// Loads `tx` into the shared buffer at offset zero, ready for a
            /// master's `Rd_BUF` command.
            ///
            /// # Panics
            ///
            /// Panics if `tx` is empty or longer than [`MAX_TRANSFER`].
            pub fn load(&self, tx: &[u8]) {
                self.load_at(0, tx);
            }

            /// Loads `tx` into the shared buffer at `address`.
            ///
            /// The address is the byte offset a master puts in its address
            /// phase, so several buffers can coexist in the 64 bytes.
            ///
            /// # Panics
            ///
            /// Panics if `tx` is empty, or if it does not fit between `address`
            /// and the end of the buffer.
            pub fn load_at(&self, address: u8, tx: &[u8]) {
                let start = usize::from(address);
                assert!(
                    !tx.is_empty() && start + tx.len() <= MAX_TRANSFER,
                    "a shared-buffer transaction holds 1 to {MAX_TRANSFER} bytes"
                );
                for (index, byte) in tx.iter().enumerate() {
                    self.write_byte(start + index, *byte);
                }
            }

            /// Copies `data.len()` bytes out of the shared buffer at `address`.
            ///
            /// # Panics
            ///
            /// Panics if the slice does not fit between `address` and the end of
            /// the buffer.
            pub fn copy_from(&self, address: u8, data: &mut [u8]) {
                let start = usize::from(address);
                assert!(
                    start + data.len() <= MAX_TRANSFER,
                    "the slice does not fit into the shared buffer"
                );
                for (index, byte) in data.iter_mut().enumerate() {
                    *byte = self.read_byte(start + index);
                }
            }

            /// Clears the transaction state, so the master can start.
            ///
            /// Call this before [`load`](Self::load) / [`load_at`](Self::load_at)
            /// and before the master begins: the soft reset drops whatever the
            /// previous transaction left in the shift logic.
            pub fn arm(&self) {
                let r = self.regs();
                r.spi_dma_int_clr.write_bits(u32::MAX);
                r.spi_slave.trigger_spi_soft_reset();
            }

            /// Waits for a master's `Rd_BUF` command to clock the shared buffer
            /// out.
            ///
            /// # Panics
            ///
            /// Panics if the master sends a command the slave does not support,
            /// or if no master clocks the buffer before the spin bound expires.
            pub fn wait_read(&self) {
                let r = self.regs();
                spin::spin_wait_max(16 * spin::SPIN_TIMEOUT, "SPI slave read", || {
                    r.spi_dma_int_raw.spi_slv_rd_buf_done_int_raw()
                });
                assert!(
                    !r.spi_dma_int_raw.spi_slv_cmd_err_int_raw(),
                    "the master sent a command the slave does not support"
                );
            }

            /// Waits for a master's `Wr_BUF` command and copies what it wrote
            /// into `rx`, returning the number of bytes received.
            ///
            /// The master decides the length, so the count can be smaller — or
            /// larger — than the slice. The address byte it sent selects the
            /// buffer offset and is available through
            /// [`last_address`](Self::last_address).
            ///
            /// # Panics
            ///
            /// Panics if the master sends a command the slave does not support,
            /// or if no master clocks a transaction before the spin bound
            /// expires.
            pub fn wait_written(&self, rx: &mut [u8]) -> usize {
                let r = self.regs();
                spin::spin_wait_max(16 * spin::SPIN_TIMEOUT, "SPI slave write", || {
                    r.spi_dma_int_raw.spi_slv_wr_buf_done_int_raw()
                });
                assert!(
                    !r.spi_dma_int_raw.spi_slv_cmd_err_int_raw(),
                    "the master sent a command the slave does not support"
                );

                let address = r.spi_slave1.spi_slv_last_addr() as usize;
                let bits = r.spi_slave1.spi_slv_data_bitlen() as usize;
                // The address byte indexes the shared buffer, so the data can
                // start anywhere inside the 64 bytes.
                let room = MAX_TRANSFER.saturating_sub(address);
                let received = (bits / 8).min(rx.len()).min(room);
                for (index, byte) in rx.iter_mut().enumerate().take(received) {
                    *byte = self.read_byte(address + index);
                }
                received
            }

            // ================================================================
            // DMA commands (Wr_DMA / Rd_DMA)
            // ================================================================

            /// Whether the slave answers four-line commands.
            ///
            /// A master switches it with the `En_QPI` command (`0x06`) and back
            /// with `Ex_QPI` (`0xDD`); in QPI mode the command, address and data
            /// phases are all four lines wide (TRM 44.10.2, QPI table).
            #[inline]
            pub fn qpi_mode(&self) -> bool {
                self.regs().spi_user.spi_qpi_mode()
            }

            /// Drops QPI mode without the `Ex_QPI` command.
            #[inline]
            pub fn exit_qpi(&self) {
                self.regs().spi_user.clr_spi_qpi_mode();
            }

            /// Presents `rx` to the engine for a master's `Wr_DMA` command.
            ///
            /// The command byte the master sends names the transfer, so this only
            /// arms the receive list; [`finish_receive_dma`](Self::finish_receive_dma)
            /// collects the result once the master clocked it.
            ///
            /// `descriptors` needs `ceil(rx.len() / 4095)` entries, and `rx` has
            /// to be word aligned; both are the rules of [`crate::dma`].
            ///
            /// # Errors
            ///
            /// [`dma::Error::NotEnoughDescriptors`] if the array is too small.
            pub fn arm_receive_dma(
                &self,
                rx: &mut [u8],
                dma: &impl ReceiveChannel,
                descriptors: &[Descriptor],
            ) -> Result<(), dma::Error> {
                let len = rx.len();
                if len == 0 {
                    return Ok(());
                }
                let chain = Chain::new(descriptors);
                let used = chain.mount(rx.as_mut_ptr(), len)?;

                let r = self.regs();
                r.spi_dma_conf.clr_spi_dma_tx_ena();
                r.spi_dma_conf.trigger_spi_dma_afifo_rst();
                r.spi_dma_conf.trigger_spi_rx_afifo_rst();
                // End of file comes from the end of the transaction, not from a
                // byte counter, and this is a one-shot transfer.
                r.spi_dma_conf.clr_spi_rx_eof_en();
                r.spi_dma_conf.clr_spi_dma_slv_seg_trans_en();
                r.spi_dma_conf.set_spi_dma_rx_ena();
                r.spi_dma_int_clr.write_bits(u32::MAX);
                r.spi_slave.trigger_spi_soft_reset();

                Self::prepare_rx_dma(dma, AxiPeripheral::$axi);
                cache::writeback_invalidate(rx.as_mut_ptr().cast(), len);
                dma.start_chain(chain.head());
                let _ = used;
                Ok(())
            }

            /// Waits for the armed `Wr_DMA` transaction and returns how many
            /// bytes the master wrote.
            ///
            /// The count comes from the descriptors the engine filled, so `rx` is
            /// limited to what the chain covers.
            ///
            /// # Errors
            ///
            /// [`dma::Error::Timeout`] if the master does not finish the
            /// transaction within `timeout_us`.
            ///
            /// # Panics
            ///
            /// Panics if the master sends a command the slave does not support,
            /// or if the descriptors do not cover `rx`.
            pub fn finish_receive_dma(
                &self,
                rx: &mut [u8],
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<usize, dma::Error> {
                let len = rx.len();
                if len == 0 {
                    return Ok(0);
                }
                let used = len.div_ceil(dma::descriptor::MAX_LEN);
                assert!(
                    used <= descriptors.len(),
                    "the descriptor array does not cover the buffer"
                );
                let deadline = delay::micros() + timeout_us;
                // The write-back of the last descriptor is what proves the bytes
                // reached memory.
                wait_for_descriptor(&descriptors[used - 1], deadline)?;

                let r = self.regs();
                assert!(
                    !r.spi_dma_int_raw.spi_slv_cmd_err_int_raw(),
                    "the master sent a command the slave does not support"
                );
                r.spi_dma_conf.clr_spi_dma_rx_ena();
                r.spi_dma_int_clr.write_bits(u32::MAX);
                let received: usize = descriptors[..used]
                    .iter()
                    .map(|descriptor| descriptor.length())
                    .sum();
                let received = received.min(len);
                cache::invalidate(rx.as_mut_ptr().cast(), len);
                Ok(received)
            }

            /// Presents `tx` to the engine for a master's `Rd_DMA` command.
            ///
            /// # Errors
            ///
            /// [`dma::Error::NotEnoughDescriptors`] if the array is too small.
            pub fn arm_send_dma(
                &self,
                tx: &[u8],
                dma: &impl TransmitChannel,
                descriptors: &[Descriptor],
            ) -> Result<(), dma::Error> {
                if tx.is_empty() {
                    return Ok(());
                }
                let chain = Chain::new(descriptors);
                chain.mount_eof(tx.as_ptr() as *mut u8, tx.len())?;

                let r = self.regs();
                r.spi_dma_conf.clr_spi_dma_rx_ena();
                r.spi_dma_conf.trigger_spi_dma_afifo_rst();
                r.spi_dma_conf.trigger_spi_rx_afifo_rst();
                r.spi_dma_conf.clr_spi_rx_eof_en();
                r.spi_dma_conf.clr_spi_dma_slv_seg_trans_en();
                r.spi_dma_conf.set_spi_dma_tx_ena();
                r.spi_dma_int_clr.write_bits(u32::MAX);
                r.spi_slave.trigger_spi_soft_reset();

                Self::prepare_tx_dma(dma, AxiPeripheral::$axi);
                cache::writeback(tx.as_ptr().cast(), tx.len());
                dma.start_chain(chain.head());
                Ok(())
            }

            /// Waits for the armed `Rd_DMA` transaction to finish.
            ///
            /// # Errors
            ///
            /// [`dma::Error::Timeout`] if the master does not finish the
            /// transaction within `timeout_us`.
            ///
            /// # Panics
            ///
            /// Panics if the master sends a command the slave does not support.
            pub fn finish_send_dma(
                &self,
                tx: &[u8],
                descriptors: &[Descriptor],
                timeout_us: u64,
            ) -> Result<(), dma::Error> {
                if tx.is_empty() {
                    return Ok(());
                }
                let used = tx.len().div_ceil(dma::descriptor::MAX_LEN);
                assert!(
                    used <= descriptors.len(),
                    "the descriptor array does not cover the buffer"
                );
                let deadline = delay::micros() + timeout_us;
                wait_for_descriptor(&descriptors[used - 1], deadline)?;

                let r = self.regs();
                assert!(
                    !r.spi_dma_int_raw.spi_slv_cmd_err_int_raw(),
                    "the master sent a command the slave does not support"
                );
                r.spi_dma_conf.clr_spi_dma_tx_ena();
                r.spi_dma_int_clr.write_bits(u32::MAX);
                Ok(())
            }

            /// Connects and configures a transmit channel for slave traffic.
            fn prepare_tx_dma(dma: &impl TransmitChannel, peripheral: AxiPeripheral) {
                dma.connect_to(peripheral);
                dma.check_owner(true);
                dma.descriptor_burst(true);
                dma.auto_writeback(true);
                // The slave has no transaction to end, so its list is a plain
                // stream: do not let the engine fence on the last buffer.
                dma.eof_till_data_popped(false);
                dma.clear_all_interrupts();
                dma.reset_channel();
            }

            /// Connects and configures a receive channel for slave traffic.
            fn prepare_rx_dma(dma: &impl ReceiveChannel, peripheral: AxiPeripheral) {
                dma.connect_to(peripheral);
                dma.check_owner(true);
                dma.descriptor_burst(true);
                dma.clear_all_interrupts();
                dma.reset_channel();
            }

            /// Programs the clock mode.
            fn apply_mode(spi: &$PAC, mode: Mode) {
                match mode {
                    Mode::_0 => {
                        spi.spi_misc.clr_spi_ck_idle_edge();
                        spi.spi_user.clr_spi_rsck_i_edge();
                        spi.spi_user.clr_spi_tsck_i_edge();
                        spi.spi_slave.clr_spi_clk_mode_13();
                    }
                    Mode::_1 => {
                        spi.spi_misc.clr_spi_ck_idle_edge();
                        spi.spi_user.set_spi_rsck_i_edge();
                        spi.spi_user.set_spi_tsck_i_edge();
                        spi.spi_slave.set_spi_clk_mode_13();
                    }
                    Mode::_2 => {
                        spi.spi_misc.set_spi_ck_idle_edge();
                        spi.spi_user.set_spi_rsck_i_edge();
                        spi.spi_user.set_spi_tsck_i_edge();
                        spi.spi_slave.clr_spi_clk_mode_13();
                    }
                    Mode::_3 => {
                        spi.spi_misc.set_spi_ck_idle_edge();
                        spi.spi_user.clr_spi_rsck_i_edge();
                        spi.spi_user.clr_spi_tsck_i_edge();
                        spi.spi_slave.set_spi_clk_mode_13();
                    }
                }
            }

            /// Reads one byte out of the controller's data buffer.
            fn read_byte(&self, index: usize) -> u8 {
                (self.read_word(index / 4) >> (8 * (index % 4))) as u8
            }

            /// Writes one byte into the controller's data buffer.
            fn write_byte(&self, index: usize, byte: u8) {
                let shift = 8 * (index % 4);
                let word = self.read_word(index / 4);
                self.write_word(
                    index / 4,
                    (word & !(0xffu32 << shift)) | (u32::from(byte) << shift),
                );
            }

            fn read_word(&self, index: usize) -> u32 {
                // SAFETY: `SPI_W0`..`SPI_W15` are the 16 consecutive words of the
                // data buffer (TRM 46.5.6); the index stays inside it.
                unsafe { core::ptr::read_volatile(self.word_ptr(index)) }
            }

            fn write_word(&self, index: usize, value: u32) {
                // SAFETY: see `read_word`.
                unsafe { core::ptr::write_volatile(self.word_ptr(index) as *mut u32, value) }
            }

            fn word_ptr(&self, index: usize) -> *const u32 {
                debug_assert!(index < MAX_TRANSFER / 4);
                // SAFETY: the peripheral is mapped for the program's lifetime.
                unsafe { (core::ptr::addr_of!(self.regs().spi_w0) as *const u32).add(index) }
            }
        }
    };
}

impl_spi_slave_hd!(
    SpiSlaveHd2,
    SPI2,
    spi2,
    2,
    clock: clock_spi2, axi: Spi2,
    ck_in: SPI2_CK_PAD_IN,
    data: &[
        (OutputSignal::SPI2_D_PAD_OUT, InputSignal::SPI2_D_PAD_IN),
        (OutputSignal::SPI2_Q_PAD_OUT, InputSignal::SPI2_Q_PAD_IN),
        (OutputSignal::SPI2_WP_PAD_OUT, InputSignal::SPI2_WP_PAD_IN),
        (OutputSignal::SPI2_HOLD_PAD_OUT, InputSignal::SPI2_HOLD_PAD_IN),
    ],
    cs_in: SPI2_CS_PAD_IN
);

impl_spi_slave_hd!(
    SpiSlaveHd3,
    SPI3,
    spi3,
    3,
    clock: clock_spi3, axi: Spi3,
    ck_in: SPI3_CK_PAD_IN,
    data: &[
        (OutputSignal::SPI3_D_PAD_OUT, InputSignal::SPI3_D_PAD_IN),
        (OutputSignal::SPI3_QO_PAD_OUT, InputSignal::SPI3_Q_PAD_IN),
        (OutputSignal::SPI3_WP_PAD_OUT, InputSignal::SPI3_WP_PAD_IN),
        (OutputSignal::SPI3_HOLD_PAD_OUT, InputSignal::SPI3_HOLD_PAD_IN),
    ],
    cs_in: SPI3_CS_PAD_IN
);
