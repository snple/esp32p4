//! Runs the LP peripheral self-test image and prints what it measured.
//!
//! The LP image exercises the pin model, LP GPIO interrupts, the UART looped
//! back through one pad, an I2C probe, the LP timer and the LP watchdog, and
//! leaves one number per check in the shared window. This side only loads it,
//! starts it and prints the slots, so every value here was produced by LP code
//! running on the LP core.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::delay;
use esp32p4_hal::gpio::{PinOps, Pins};
use esp32p4_hal::i2c::{I2c1Slave, SlaveConfig};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_LEN, LpState};
use esp32p4_lp::{Config, LpCore};

const LP_PERIPHERALS: &[u8] =
    include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_peripherals.elf"));

/// How long to wait for the image to fill its slots, in 10 us steps.
const WAIT_STEPS: u32 = 2_000_000;

/// SCL is the GPIO14–GPIO15 shorted pair, SDA the GPIO6–GPIO7 pair; the LP
/// image drives 15/7 and this side answers on 14/6.
const SLAVE_SCL_PIN: u32 = 14;
const SLAVE_SDA_PIN: u32 = 6;
/// Address the LP image talks to.
const SLAVE_ADDRESS: u16 = 0x50;
/// Byte the LP image reads back.
const SLAVE_READ_BYTE: u8 = 0xa5;
/// Byte the LP image writes.
const SLAVE_WRITE_BYTE: u8 = 0x5a;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    // The LP peripheral clocks have to be opened from the HP side: the image
    // cannot do it itself. Confirm by deleting this block — the UART and the
    // timer then read their registers fine but never move.
    let peri = &dp.LP_PERI;
    peri.clk_en.set_ck_en_lp_intr();
    peri.clk_en.set_ck_en_lp_uart();
    peri.clk_en.set_ck_en_lp_i2c();
    peri.clk_en.set_ck_en_lp_iomux();
    let aon = &dp.LP_AON_CLKRST.lp_aonclkrst_lp_clk_po_en;
    aon.set_lp_aonclkrst_clk_lp_bus_oen();
    aon.set_lp_aonclkrst_clk_fast_oen();
    aon.set_lp_aonclkrst_clk_aon_fast_oen();
    aon.set_lp_aonclkrst_clk_slow_oen();
    aon.set_lp_aonclkrst_clk_aon_slow_oen();

    // The LP image leaves these pads on the LP matrix after a run, and a warm
    // reset does not clear that. Hand them back before the HP slave claims
    // them, or its SCL/SDA never reach the pins.
    esp32p4_lp::release_lp_pad(SLAVE_SCL_PIN as u8);
    esp32p4_lp::release_lp_pad(SLAVE_SDA_PIN as u8);

    // The slave the LP image talks to. It is answered entirely by hardware:
    // the receive byte lands in the RX FIFO and the read byte is preloaded
    // into the TX FIFO, so no CPU service is needed while the LP core runs.
    let mut scl = pins.pin::<SLAVE_SCL_PIN>();
    let mut sda = pins.pin::<SLAVE_SDA_PIN>();
    scl.set_pull_up_enabled(true);
    sda.set_pull_up_enabled(true);
    let slave = I2c1Slave::init(
        dp.I2C1,
        &SlaveConfig::default().address(SLAVE_ADDRESS).stretch(false),
        &dp.HP_SYS_CLKRST,
    );
    slave.set_pins(scl, sda);
    slave
        .write(&[SLAVE_READ_BYTE])
        .expect("preload the slave transmit FIFO");

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        &dp.LP_AON_CLKRST,
        Config::default(),
    );
    if let Err(error) = lp.load_elf(LP_PERIPHERALS) {
        defmt::error!("load failed: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }
    let shared = lp.shared();
    // LP SRAM survives a warm reset, so stale slots would look like results.
    // SAFETY: the LP core is stopped, and the window is ordinary SRAM.
    unsafe { core::ptr::write_bytes(shared.addr() as *mut u8, 0, LP_SHARED_LEN) };

    if let Err(error) = lp.start() {
        defmt::error!("start failed: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }

    let mut steps = 0;
    let mut received = [0u8; 4];
    let mut received_len = 0;
    while shared.result() == 0 && steps < WAIT_STEPS {
        if shared.decoded_state() == Some(LpState::Fault) {
            break;
        }
        // Heartbeat 3 is "I2C is done"; read the slave FIFO before the LP
        // image's UART checks take over the wires, then release it.
        if shared.heartbeat() >= 3 && shared.arg0() == 0 {
            received_len = slave.read_available(&mut received);
            shared.set_arg0(1);
        }
        steps += 1;
        delay::delay_us(10);
    }

    if shared.decoded_state() == Some(LpState::Fault) {
        defmt::error!(
            "LP fault: cause {:#x} at {:#x}",
            shared.fault_cause(),
            shared.fault_pc()
        );
    } else if shared.result() == 0 {
        defmt::error!(
            "LP image did not finish; heartbeat {} state {:?}",
            shared.heartbeat(),
            shared.decoded_state()
        );
    }

    check("gpio readback", shared.slot(0) == 1, || {
        defmt::info!("slot 0 = {}", shared.slot(0))
    });
    // A working handler clears the status bit before the polling loop sees it,
    // so the two counts are reported together rather than checked alone.
    check(
        "gpio interrupt",
        shared.slot(1) + shared.slot(2) >= 2,
        || {
            defmt::info!(
                "status seen = {}, edges = {}",
                shared.slot(1),
                shared.slot(2)
            )
        },
    );
    // No wire is assumed: the transmit path is checked by reading the pad back.
    check("uart internal loop", shared.slot(3) == 0x5a, || {
        defmt::info!("internal byte = {:#04x}", shared.slot(3))
    });
    check("uart txd drives pad", shared.slot(8) & 0x3 == 0x3, || {
        defmt::info!(
            "txd levels = {:#06b} (bit0/1: pad6 idle low, bit2/3: pad7 idle low), status = {:#010x}",
            shared.slot(8),
            shared.slot(9)
        )
    });
    if shared.slot(8) & 0xc != 0xc {
        defmt::warn!(
            "pad7 levels = {:#04b}: GPIO6 and GPIO7 are not connected",
            (shared.slot(8) >> 2) & 0x3
        );
    }
    // Low byte: first byte received, next byte: how many arrived.
    let matrix = shared.slot(12);
    check(
        "uart matrix loop",
        (matrix & 0xffff) == 0x2211 && (matrix >> 16) & 0xff == 3,
        || {
            defmt::info!(
                "matrix bytes = {:#04x} {:#04x}, count = {}, INT_RAW = {:#010x}",
                matrix & 0xff,
                (matrix >> 8) & 0xff,
                (matrix >> 16) & 0xff,
                shared.slot(9)
            )
        },
    );
    check("i2c nack", shared.slot(13) == 1, || {
        defmt::info!("absent address did not NACK")
    });
    check(
        "i2c slave received",
        received_len == 1 && received[0] == SLAVE_WRITE_BYTE,
        || {
            defmt::info!(
                "bytes = {}, first = {:#04x}, int_raw = {:#06x}",
                received_len,
                received[0],
                shared.slot(10)
            )
        },
    );
    check(
        "i2c read",
        shared.slot(4) == 3 && shared.slot(7) == u32::from(SLAVE_READ_BYTE),
        || {
            defmt::info!(
                "result = {}, byte = {:#04x}, int_raw = {:#06x}, conf_upgate = {}",
                shared.slot(4),
                shared.slot(7),
                shared.slot(10),
                shared.slot(19)
            )
        },
    );
    check("lp timer", shared.slot(5) >= 1, || {
        defmt::info!(
            "ticks = {}, counter delta = {}, lp_int_raw = {:#010x}",
            shared.slot(5),
            shared.slot(11),
            shared.slot(18)
        )
    });
    check("lp watchdog", shared.slot(6) >= 1, || {
        defmt::info!("fires = {}", shared.slot(6))
    });
    check("uart direct loop", shared.slot(16) == 0x3c, || {
        defmt::info!("byte = {:#04x}", shared.slot(16))
    });
    check("i2c idle high", shared.slot(17) == 0x3, || {
        defmt::info!("levels = {:#04b}", shared.slot(17))
    });

    loop {
        defmt::info!(
            "summary: gpio={} irq={} uart_int={:#04x} uart_txd={:#06b} uart_mtx={:#08x} uart_dir={:#04x} i2c={} timer={} wdt={}",
            shared.slot(0),
            shared.slot(1) + shared.slot(2),
            shared.slot(3),
            shared.slot(8),
            shared.slot(12),
            shared.slot(16),
            shared.slot(4),
            shared.slot(5),
            shared.slot(6)
        );
        delay::delay_ms(2_000);
    }
}

fn check(name: &str, pass: bool, detail: impl Fn()) {
    if pass {
        defmt::info!("PASS {}", name);
    } else {
        defmt::error!("FAIL {}", name);
        detail();
    }
}
