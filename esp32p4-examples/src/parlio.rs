//! PARL_IO loopback: the transmit half drives the receive half through the same
//! pads.
//!
//! No external hardware is needed. Every data pad is routed both as a PARL_IO
//! output and as the matching PARL_IO input, so the GPIO matrix loops the bus
//! back into the chip:
//!
//! ```text
//!   GPIO20  CLK_TX_out ──► PAD_CLK_RX
//!   GPIO21  TXD[0]     ──► RXD[0]
//!   GPIO22  TXD[1]     ──► RXD[1]
//!   GPIO23  TXD[2]     ──► RXD[2]
//!   GPIO17  TXD[3]     ──► RXD[3]
//!   GPIO16  TX_CS      ──► RXD[15] (external enable, active low)
//! ```
//!
//! TX is the clock master at 1 MHz with a 4-bit bus; RX treats the same clock
//! as an external (slave) clock and samples on the falling edge, when the data
//! driven on the rising edge is stable. The transmit chip select frames the
//! data: with the TRM's reset delays of zero it should be low from the first
//! data bit to the last, so the RX level enable only sees valid bus cycles.
//! That CS path is the part to check first on a board.
//!
//! Two lengths run: 64 bytes (one descriptor) and 5000 bytes (two descriptors).
//! Both are compared byte for byte.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::dma::{AxiDma, Descriptor};
use esp32p4_hal::gpio::Pins;
use esp32p4_hal::gpio::signal::{InputSignal, OutputSignal};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::parlio::{
    BusWidth, ClockSource, ParlIo, RxClockEdge, RxConfig, RxMode, TxClockEdge, TxConfig,
};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Longest payload; needs two descriptors.
const MAX: usize = 5_000;
/// Descriptors per direction.
const DESCS: usize = 2;
/// IO clock both halves run at.
const CLOCK_HZ: u32 = 1_000_000;

#[repr(align(64))]
struct Aligned([u8; MAX]);

static mut TX: Aligned = Aligned([0; MAX]);
static mut RX: Aligned = Aligned([0; MAX]);
static mut DESC_TX: [Descriptor; DESCS] = [const { Descriptor::new() }; DESCS];
static mut DESC_RX: [Descriptor; DESCS] = [const { Descriptor::new() }; DESCS];

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let hp = &dp.HP_SYS_CLKRST;
    let lpaon = &dp.LP_AON_CLKRST;
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, hp, lpaon);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, hp);

    // The clock pad carries TX out and RX in.
    let mut clk = pins.pin::<20>();
    clk.set_output_signal(OutputSignal::PARLIO_TX_CLK_PAD_OUT);
    clk.set_input_signal(InputSignal::PARLIO_RX_CLK_PAD_IN);

    // Four data lines, each routed in both directions.
    macro_rules! data_pin {
        ($pin:literal, $line:expr) => {{
            let mut pin = pins.pin::<$pin>();
            pin.set_output_signal(OutputSignal::new(188 + $line));
            pin.set_input_signal(InputSignal::new(188 + $line));
        }};
    }
    data_pin!(21, 0);
    data_pin!(22, 1);
    data_pin!(23, 2);
    data_pin!(17, 3);

    // The transmit chip select also feeds RXD[15], which RX uses as its level
    // enable. CS is active low, so the enable is inverted.
    let mut cs = pins.pin::<16>();
    cs.set_output_signal(OutputSignal::PARLIO_TX_CS_PAD_OUT);
    cs.set_input_signal(InputSignal::PARLIO_RX_DATA15_PAD_IN);

    let parlio = ParlIo::init(dp.PARL_IO, hp);
    let tx_clock = parlio
        .tx_configure(
            hp,
            lpaon,
            &TxConfig {
                clock_source: ClockSource::Xtal,
                clock_hz: CLOCK_HZ,
                bus_width: BusWidth::Four,
                clock_edge: TxClockEdge::Rising,
                ..TxConfig::default()
            },
        )
        .unwrap();
    let rx_clock = parlio
        .rx_configure(
            hp,
            lpaon,
            &RxConfig {
                clock_source: ClockSource::External,
                external_clock_hz: tx_clock.clock_hz,
                bus_width: BusWidth::Four,
                clock_edge: RxClockEdge::Falling,
                mode: RxMode::Level { active_low: true },
                enable_line: 15,
                ..RxConfig::default()
            },
        )
        .unwrap();
    defmt::info!(
        "TX {} Hz from {}, RX {} Hz from pad",
        tx_clock.clock_hz,
        tx_clock.source_hz,
        rx_clock.clock_hz
    );

    let dma = AxiDma::init(dp.AXI_DMA, hp);
    let tx = dma.tx_channel::<0>();
    let rx = dma.rx_channel::<0>();

    for len in [64usize, MAX] {
        let tx_buf = unsafe { &mut *core::ptr::addr_of_mut!(TX) };
        let rx_buf = unsafe { &mut *core::ptr::addr_of_mut!(RX) };
        for (index, byte) in tx_buf.0[..len].iter_mut().enumerate() {
            *byte = (index as u32 * 37 + 11) as u8;
        }
        rx_buf.0[..len].fill(0);

        let descriptors_tx = unsafe { &mut *core::ptr::addr_of_mut!(DESC_TX) };
        let descriptors_rx = unsafe { &mut *core::ptr::addr_of_mut!(DESC_RX) };

        // RX first: the slave has to be listening before the master clocks.
        parlio
            .rx_begin(hp, &rx, &mut rx_buf.0[..len], descriptors_rx)
            .unwrap();
        parlio
            .tx_begin(hp, &tx, &tx_buf.0[..len], descriptors_tx)
            .unwrap();
        parlio.tx_wait(hp, &tx).unwrap();
        parlio.rx_wait(hp, &rx, &mut rx_buf.0[..len]).unwrap();

        let mismatches = tx_buf.0[..len]
            .iter()
            .zip(&rx_buf.0[..len])
            .filter(|(sent, received)| sent != received)
            .count();
        defmt::info!("{} bytes: {} mismatch(es)", len, mismatches);
    }

    defmt::info!("parlio loopback done");
    loop {
        core::hint::spin_loop();
    }
}
