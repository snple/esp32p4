//! Runs GP-SPI2 as an eight-line (octal) master and checks every data line.
//!
//! GP-SPI3 has no eight-line mode, so the slave side samples one line at a
//! time in its normal full-duplex mode: with eight lines the master puts bit
//! `k` of every byte on line `Dk` and one byte per clock, so the sampled line
//! carries one bit per clock and reveals exactly where the bits landed.
//!
//! Ten wires:
//!
//! ```text
//!   SPI2 (master)            SPI3 (slave, sampling pad)
//!   GPIO20 SCK    ─────────► GPIO16 SCK
//!   GPIO23 CS     ─────────► GPIO19 CS
//!   GPIO21 D0     ─────────► GPIO17   (D0 check)
//!   GPIO22 D1     ─────────► GPIO18   (D1 check)
//!   GPIO32 D2     ─────────► GPIO26   (D2 check)
//!   GPIO33 D3     ─────────► GPIO27   (D3 check)
//!   GPIO46 D4     ─────────► GPIO2    (D4 check)
//!   GPIO47 D5     ─────────► GPIO3    (D5 check)
//!   GPIO48 D6     ─────────► GPIO4    (D6 check)
//!   GPIO6  D7     ─────────► GPIO5    (D7 check)
//! ```
//!
//! Each run sends eight bytes and expects the eight bits of one line back.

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
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::spi::{Config, DataLines, Frame, LineWidths, SlaveConfig, Spi2, SpiSlave3};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// SCK frequency; the slave follows the master, so it needs no clock setting.
const FREQUENCY: u32 = 1_000_000;

/// Eight bytes: one clock each in the eight-line mode.
const PAYLOAD: [u8; 8] = [0x5a, 0xa5, 0x0f, 0xf0, 0x33, 0xcc, 0x81, 0x18];

/// What line `line` carries: bit `line` of every payload byte, most significant
/// byte first.
const fn expected(line: u32) -> u8 {
    let mut byte = 0u8;
    let mut index = 0;
    while index < PAYLOAD.len() {
        byte = (byte << 1) | ((PAYLOAD[index] >> line) & 1);
        index += 1;
    }
    byte
}

/// Samples one master line with the slave's data input.
macro_rules! sample_line {
    ($pins:expr, $master:expr, $slave:expr, $line:literal, $pad:literal) => {{
        // The slave only needs its data input; its transmit line goes to a pad
        // that is part of no wire pair, so it cannot fight the sampled line.
        $slave.set_pins(
            $pins.pin::<16>(),
            $pins.pin::<$pad>(),
            $pins.pin::<15>(),
            $pins.pin::<19>(),
        );
        $slave.start(&[0xffu8; 1]);
        let mut frame = Frame::write(&PAYLOAD).lines(LineWidths::OCTAL);
        $master.execute(&mut frame);
        let mut rx = [0u8; 4];
        let clocked = $slave.finish(&mut rx);
        assert_eq!(clocked, 1, "line {} clocked {} bytes", $line, clocked);
        assert_eq!(
            rx[0],
            expected($line),
            "line {} sampled 0x{:02x}, expected 0x{:02x}",
            $line,
            rx[0],
            expected($line)
        );
        defmt::info!("D{} (GPIO{}) carried 0x{:02x}", $line, $pad, rx[0]);
    }};
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let pins = esp32p4_hal::gpio::Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    delay::delay_ms(2_000);

    // GPIO6 belongs to the LP domain as well, and the LP pad mux survives a warm
    // reset: without this the HP GPIO output never reaches the pad.
    esp32p4_lp::release_lp_pad(6);

    let master = Spi2::init(
        dp.SPI2,
        &Config::default()
            .frequency(FREQUENCY)
            .lines(DataLines::Octal)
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
            pins.pin::<46>(),
            pins.pin::<47>(),
            pins.pin::<48>(),
            pins.pin::<6>(),
        ),
    );
    master.set_cs(pins.pin::<23>());

    let slave = SpiSlave3::init(dp.SPI3, &SlaveConfig::default(), &dp.HP_SYS_CLKRST);

    defmt::info!(
        "SPI{} octal master, SPI{} sampling slave",
        Spi2::NUM,
        SpiSlave3::NUM
    );

    sample_line!(pins, master, slave, 0, 17);
    sample_line!(pins, master, slave, 1, 18);
    sample_line!(pins, master, slave, 2, 26);
    sample_line!(pins, master, slave, 3, 27);
    sample_line!(pins, master, slave, 4, 2);
    sample_line!(pins, master, slave, 5, 3);
    sample_line!(pins, master, slave, 6, 4);
    sample_line!(pins, master, slave, 7, 5);

    defmt::info!("SPI eight-line data phase verified on all eight lines");

    loop {
        delay::delay_ms(1_000);
    }
}
