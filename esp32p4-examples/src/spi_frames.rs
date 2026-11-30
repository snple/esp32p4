//! Runs GP-SPI2 master frames against a GP-SPI3 half-duplex slave.
//!
//! Six wires, both controllers on the same board:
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
//! The master sends the command, address and dummy phases a half-duplex slave
//! expects, and the slave answers out of its 64-byte shared buffer. Every
//! direction runs with a 1-, 2- and 4-line data phase, which covers the frame
//! API, the multi-line data modes on both sides, and the slave's command
//! decoding. The last step repeats both directions through GDMA-AXI
//! (`execute_write_dma` / `execute_read_dma`) with the whole 64-byte buffer.

#![no_std]
#![no_main]

// The default `defmt-usb` transport installs the USB Serial/JTAG logger; `main`
// opens its port first so log statements are not dropped.
// `--no-default-features --features defmt-rtt` selects RTT instead.
#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::delay;
use esp32p4_hal::dma::{AxiDma, Descriptor};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::spi::{
    Config, DataLines, Frame, HdConfig, LineWidths, MAX_TRANSFER, Spi2, SpiSlaveHd3,
};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// SCK frequency; the slave follows the master, so it needs no clock setting.
const FREQUENCY: u32 = 1_000_000;

/// Master pins.
const MASTER_SCK: u32 = 20;
const MASTER_CS: u32 = 23;

/// Slave pins.
const SLAVE_SCK: u32 = 16;
const SLAVE_CS: u32 = 19;

/// One descriptor per DMA frame; the payload fits one (64 bytes).
static mut DESCRIPTORS: [Descriptor; 2] = [const { Descriptor::new() }; 2];

/// One data-phase width with the commands a half-duplex slave expects for it:
/// `(lines, master writes, master reads)` (TRM 44.10.2).
const WIDTHS: [(DataLines, u8, u8); 3] = [
    (DataLines::Single, 0x01, 0x02),
    (DataLines::Dual, 0x11, 0x12),
    (DataLines::Quad, 0x21, 0x22),
];

/// Line counts of a frame with a serial command and address.
const fn line_widths(lines: DataLines) -> LineWidths {
    match lines {
        DataLines::Single => LineWidths::SINGLE,
        DataLines::Dual => LineWidths::DUAL,
        DataLines::Quad => LineWidths::QUAD,
        DataLines::Octal => LineWidths::OCTAL,
    }
}

/// What the master sends, the slave checks.
fn master_pattern(len: usize) -> [u8; MAX_TRANSFER] {
    let mut buffer = [0u8; MAX_TRANSFER];
    for (index, byte) in buffer.iter_mut().enumerate().take(len) {
        *byte = (index as u32 * 7 + 0x31) as u8;
    }
    buffer
}

/// What the slave sends, the master checks.
fn slave_pattern(len: usize) -> [u8; MAX_TRANSFER] {
    let mut buffer = [0u8; MAX_TRANSFER];
    for (index, byte) in buffer.iter_mut().enumerate().take(len) {
        *byte = (index as u32 * 11 + 0xa4) as u8;
    }
    buffer
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let pins = esp32p4_hal::gpio::Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    let master = Spi2::init(
        dp.SPI2,
        &Config::default()
            .frequency(FREQUENCY)
            .lines(DataLines::Quad)
            .cs_timing(1, 1),
        &dp.HP_SYS_CLKRST,
    );
    master.set_data_pins(
        pins.pin::<MASTER_SCK>(),
        (
            pins.pin::<21>(),
            pins.pin::<22>(),
            pins.pin::<32>(),
            pins.pin::<33>(),
        ),
    );
    master.set_cs(pins.pin::<MASTER_CS>());

    let slave = SpiSlaveHd3::init(
        dp.SPI3,
        &HdConfig::default().lines(DataLines::Quad),
        &dp.HP_SYS_CLKRST,
    );
    slave.set_pins(
        pins.pin::<SLAVE_SCK>(),
        (
            pins.pin::<17>(),
            pins.pin::<18>(),
            pins.pin::<26>(),
            pins.pin::<27>(),
        ),
        pins.pin::<SLAVE_CS>(),
    );

    // Give the monitor time to attach before the first frame leaves the port.
    delay::delay_ms(2_000);

    defmt::info!(
        "SPI{} master at {} Hz against SPI{} half-duplex slave",
        Spi2::NUM,
        master.frequency(),
        SpiSlaveHd3::NUM
    );

    const LEN: usize = 6;
    let mut rx = [0u8; MAX_TRANSFER];

    for (lines, write_command, read_command) in WIDTHS {
        // Master writes into the slave's shared buffer.
        let tx = master_pattern(LEN);
        slave.arm();
        let mut frame = Frame::write(&tx[..LEN])
            .command(u16::from(write_command), 8)
            .address(0, 8)
            .dummy(8)
            .lines(line_widths(lines));
        master.execute(&mut frame);
        let received = slave.wait_written(&mut rx);
        assert_eq!(
            received, LEN,
            "{:?}: slave received {} bytes",
            lines, received
        );
        assert_eq!(rx[..LEN], tx[..LEN], "{:?}: slave data mismatch", lines);
        assert_eq!(slave.last_command(), write_command);
        assert_eq!(slave.last_address(), 0);

        // And reads what the slave loaded into it.
        let tx = slave_pattern(LEN);
        slave.arm();
        slave.load(&tx[..LEN]);
        let mut frame = Frame::read(&mut rx[..LEN])
            .command(u16::from(read_command), 8)
            .address(0, 8)
            .dummy(8)
            .lines(line_widths(lines));
        master.execute(&mut frame);
        slave.wait_read();
        assert_eq!(rx[..LEN], tx[..LEN], "{:?}: master data mismatch", lines);

        defmt::info!("{:?} data phase: both directions verified", lines);
    }

    // The same two directions through GDMA-AXI, which moves a larger payload
    // without the CPU buffer in the way.
    let dma = AxiDma::init(dp.AXI_DMA, &dp.HP_SYS_CLKRST);
    let tx_dma = dma.tx_channel::<0>();
    let rx_dma = dma.rx_channel::<0>();
    let descriptors = unsafe { &mut *core::ptr::addr_of_mut!(DESCRIPTORS) };

    let tx = master_pattern(MAX_TRANSFER);
    slave.arm();
    let frame = Frame::write(&tx)
        .command(0x21, 8)
        .address(0, 8)
        .dummy(8)
        .lines(LineWidths::QUAD);
    master
        .execute_write_dma(&frame, &tx_dma, descriptors, 100_000)
        .unwrap();
    let received = slave.wait_written(&mut rx);
    assert_eq!(received, MAX_TRANSFER, "DMA frame: {} bytes", received);
    assert_eq!(rx[..], tx[..], "DMA frame: slave data mismatch");

    let tx = slave_pattern(MAX_TRANSFER);
    slave.arm();
    slave.load(&tx);
    let frame = Frame::read(&mut rx)
        .command(0x22, 8)
        .address(0, 8)
        .dummy(8)
        .lines(LineWidths::QUAD);
    master
        .execute_read_dma(&frame, &rx_dma, descriptors, 100_000)
        .unwrap();
    slave.wait_read();
    assert_eq!(rx[..], tx[..], "DMA frame: master data mismatch");

    defmt::info!("DMA frames: {} bytes in both directions", MAX_TRANSFER);
    defmt::info!("SPI frame / half-duplex slave self-check passed");

    loop {
        delay::delay_ms(1_000);
    }
}
