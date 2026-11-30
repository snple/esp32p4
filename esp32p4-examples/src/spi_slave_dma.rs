//! Runs GP-SPI3 as a half-duplex slave with DMA data phases and QPI commands.
//!
//! The same six wires as `spi_frames`:
//!
//! ```text
//!   SPI2 (master)            SPI3 (slave)
//!   GPIO20 SCK    ─────────► GPIO16 SCK
//!   GPIO23 CS     ─────────► GPIO19 CS
//!   GPIO21 D0     ─────────► GPIO17 D0
//!   GPIO22 D1     ─────────► GPIO18 D1
//!   GPIO32 D2     ─────────► GPIO26 D2
//!   GPIO33 D3     ─────────► GPIO27 D3
//! ```
//!
//! Four things the shared-buffer commands of `spi_frames` do not touch:
//!
//! 1. `Wr_DMA` (`0x03`): the master writes, the slave's receive list takes it.
//! 2. `Rd_DMA` (`0x04`): the master reads, the slave's transmit list feeds it.
//! 3. `Wr_DMA`/`Rd_DMA` again with four-line data (`0x23`/`0x24`).
//! 4. QPI: `En_QPI` (`0x06`) switches the slave to four-line commands, `0xA1`
//!    and `0xA2` then move data four bits per clock, `0xDD` switches back.

#![no_std]
#![no_main]

// The default `defmt-usb` transport installs the USB Serial/JTAG logger; `main`
// opens its port first so log statements are not dropped.
// `--no-default-features --features defmt-rtt` selects RTT instead.
#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::dma::{AxiDma, Descriptor};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::spi::{
    Config, DataLines, Frame, HdConfig, LineWidths, MAX_TRANSFER, Spi2, SpiSlaveHd3,
};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// SCK frequency; the slave follows the master, so it needs no clock setting.
const FREQUENCY: u32 = 1_000_000;

/// DMA buffers have to be word aligned, so they live behind this wrapper.
#[repr(align(4))]
struct Buffer([u8; MAX_TRANSFER]);

impl Buffer {
    const fn new() -> Self {
        Self([0; MAX_TRANSFER])
    }
}

/// One receive or transmit chain of the slave; 64 bytes fit one descriptor.
static mut SLAVE_BUFFER: Buffer = Buffer::new();
static mut DESCRIPTORS: [Descriptor; 2] = [const { Descriptor::new() }; 2];

/// What the master sends, the slave checks.
fn master_pattern(len: usize) -> [u8; MAX_TRANSFER] {
    let mut buffer = [0u8; MAX_TRANSFER];
    for (index, byte) in buffer.iter_mut().enumerate().take(len) {
        *byte = (index as u32 * 13 + 0x27) as u8;
    }
    buffer
}

/// What the slave sends, the master checks.
fn slave_pattern(len: usize) -> [u8; MAX_TRANSFER] {
    let mut buffer = [0u8; MAX_TRANSFER];
    for (index, byte) in buffer.iter_mut().enumerate().take(len) {
        *byte = (index as u32 * 17 + 0xb3) as u8;
    }
    buffer
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let pins = esp32p4_hal::gpio::Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    let dma = AxiDma::init(dp.AXI_DMA, &dp.HP_SYS_CLKRST);
    // Channel 0 is left to the master-side examples; the slave talks on 1.
    let slave_tx = dma.tx_channel::<1>();
    let slave_rx = dma.rx_channel::<1>();

    let master = Spi2::init(
        dp.SPI2,
        &Config::default()
            .frequency(FREQUENCY)
            .lines(DataLines::Quad)
            .cs_timing(1, 1),
        &dp.HP_SYS_CLKRST,
    );
    master.set_data_pins(
        pins.pin::<20>(),
        (
            pins.pin::<21>(),
            pins.pin::<22>(),
            pins.pin::<32>(),
            pins.pin::<33>(),
        ),
    );
    master.set_cs(pins.pin::<23>());

    let slave = SpiSlaveHd3::init(
        dp.SPI3,
        &HdConfig::default().lines(DataLines::Quad),
        &dp.HP_SYS_CLKRST,
    );
    slave.set_pins(
        pins.pin::<16>(),
        (
            pins.pin::<17>(),
            pins.pin::<18>(),
            pins.pin::<26>(),
            pins.pin::<27>(),
        ),
        pins.pin::<19>(),
    );

    // SAFETY: the statics are used by nothing else, and only one transfer runs
    // at a time.
    let buffer = unsafe { &mut *core::ptr::addr_of_mut!(SLAVE_BUFFER) };
    let descriptors = unsafe { &mut *core::ptr::addr_of_mut!(DESCRIPTORS) };
    let buffer = &mut buffer.0[..];

    // Give the monitor time to attach before the first frame leaves the port.
    esp32p4_hal::delay::delay_ms(2_000);

    defmt::info!(
        "SPI{} master, SPI{} slave with DMA commands",
        Spi2::NUM,
        SpiSlaveHd3::NUM
    );

    for (lines, write_command, read_command) in [
        (DataLines::Single, 0x03u8, 0x04u8),
        (DataLines::Quad, 0x23, 0x24),
    ] {
        let widths = match lines {
            DataLines::Single => LineWidths::SINGLE,
            DataLines::Quad => LineWidths::QUAD,
            _ => LineWidths::SINGLE,
        };

        // The master writes into the slave's receive list.
        let tx = master_pattern(MAX_TRANSFER);
        slave
            .arm_receive_dma(buffer, &slave_rx, descriptors)
            .unwrap();
        let mut frame = Frame::write(&tx)
            .command(u16::from(write_command), 8)
            .address(0, 8)
            .dummy(8)
            .lines(widths);
        master.execute(&mut frame);
        let received = slave
            .finish_receive_dma(buffer, descriptors, 100_000)
            .unwrap();
        slave.arm();
        assert_eq!(received, MAX_TRANSFER, "{:?}: {} bytes", lines, received);
        assert_eq!(buffer[..], tx[..], "{:?}: slave data mismatch", lines);

        // And reads from the slave's transmit list.
        let tx = slave_pattern(MAX_TRANSFER);
        slave.arm_send_dma(&tx, &slave_tx, descriptors).unwrap();
        let mut frame = Frame::read(&mut buffer[..MAX_TRANSFER])
            .command(u16::from(read_command), 8)
            .address(0, 8)
            .dummy(8)
            .lines(widths);
        master.execute(&mut frame);
        slave.finish_send_dma(&tx, descriptors, 100_000).unwrap();
        slave.arm();
        assert_eq!(buffer[..], tx[..], "{:?}: master data mismatch", lines);

        defmt::info!("{:?} DMA data phase: both directions verified", lines);
    }

    // QPI: the master switches the slave to four-line commands, moves data with
    // the QPI command values, and switches back.
    let mut command = Frame::write(&[]).command(0x06, 8);
    master.execute(&mut command);
    assert!(slave.qpi_mode(), "En_QPI did not switch the slave to QPI");
    defmt::info!("En_QPI (0x06): slave answers four-line commands");

    let tx = master_pattern(8);
    slave.arm();
    let mut frame = Frame::write(&tx[..8])
        .command(0xa1, 8)
        .address(0, 8)
        .dummy(8)
        .lines(LineWidths::QPI);
    master.execute(&mut frame);
    let received = slave.wait_written(buffer);
    assert_eq!(received, 8, "QPI write: {} bytes", received);
    assert_eq!(buffer[..8], tx[..8], "QPI write: slave data mismatch");

    let tx = slave_pattern(8);
    slave.arm();
    slave.load(&tx[..8]);
    let mut frame = Frame::read(&mut buffer[..8])
        .command(0xa2, 8)
        .address(0, 8)
        .dummy(8)
        .lines(LineWidths::QPI);
    master.execute(&mut frame);
    slave.wait_read();
    assert_eq!(buffer[..8], tx[..8], "QPI read: master data mismatch");
    defmt::info!("QPI (0xA1/0xA2): both directions verified");

    let mut command = Frame::write(&[]).command(0xdd, 8).lines(LineWidths::QPI);
    master.execute(&mut command);
    assert!(!slave.qpi_mode(), "Ex_QPI did not leave QPI mode");
    defmt::info!("Ex_QPI (0xDD): back to one-line commands");

    defmt::info!("SPI slave DMA and QPI self-check passed");

    loop {
        esp32p4_hal::delay::delay_ms(1_000);
    }
}
