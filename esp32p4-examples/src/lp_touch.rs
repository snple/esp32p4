//! Touch a header pin, watch the LP core notice.
//!
//! The LP image turns GPIO6 into touch channel 5, seeds its baseline, sets the
//! threshold at 5 % of it, and then lets the Touch FSM scan on its own timer in
//! the always-on domain. This side only leaves the pad floating, starts the
//! image and prints what it reports.
//!
//! **What to do:** put a finger on the GPIO6 header pin (a jumper wire plugged
//! into the pin works even better — more electrode area). The `active` bit and
//! the press counter follow.
//!
//! ```text
//! cargo run --release --bin lp_touch
//! ```
//!
//! Measured on the ESP32-P4 v3.2 board, a finger held on the GPIO6 pin:
//!
//! ```text
//! LP_TOUCH_DATE 0x2502194, channels 0x20, baselines 3485 / 0 (threshold 174 / 0)
//! analogue path: pad reads 3484, internal capacitor 4 reads 3372
//! touch GPIO6 and watch `active` follow
//! scans  63809, active 0x0020, presses   1 | ch5 4925 (max rise 1440, min 3372)
//!   << touch detected, press #1 >>
//! scans  64536, active 0x0020, presses   1 | ch5 14514 (max rise 11029, min 3372)
//! scans  65866, active 0x0020, presses   1 | ch5 31796 (max rise 28311, min 3372)
//! ...
//! scans  90420, active 0x0000, presses   1 | ch5 3523 (max rise 43414, min 3372)
//! ```
//!
//! The reading climbs while the finger settles on the pin, peaks above 44 000
//! (12.7x the 3 485-count baseline), and drops back to the baseline once the
//! finger is lifted — `active` follows within a couple of scans, and `presses`
//! counts the rising edges.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::gpio::Pins;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::LpState;
use esp32p4_lp::{Config, LpCore};

const LP_TOUCH: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_touch.elf"));

/// How long to wait for the LP image, in 10 µs steps.
const WAIT_STEPS: u32 = 2_000_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    // The LP peripherals' clocks come from this side; the touch block's own
    // gate is opened by the image.
    let peri = &dp.LP_PERI;
    peri.clk_en.set_ck_en_lp_iomux();
    let aon = &dp.LP_AON_CLKRST.lp_aonclkrst_lp_clk_po_en;
    aon.set_lp_aonclkrst_clk_lp_bus_oen();
    aon.set_lp_aonclkrst_clk_fast_oen();
    aon.set_lp_aonclkrst_clk_aon_fast_oen();
    aon.set_lp_aonclkrst_clk_slow_oen();
    aon.set_lp_aonclkrst_clk_aon_slow_oen();

    // A finger needs a floating pad: GPIO function, input buffer off, no pulls,
    // no output driver — exactly what `init_pad` plus an input direction gives.
    // GPIO6 is touch channel 5.
    let mut pad = pins.pin::<6>();
    pad.init_pad();
    pad.set_direction_in();

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        &dp.LP_AON_CLKRST,
        Config::default(),
    );
    if let Err(error) = lp.load_elf(LP_TOUCH) {
        defmt::error!("load failed: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }
    let shared = lp.shared();
    // SAFETY: the LP core is stopped and the window is ordinary SRAM.
    unsafe { core::ptr::write_bytes(shared.addr() as *mut u8, 0, esp32p4_lp::abi::LP_SHARED_LEN) };
    if let Err(error) = lp.start() {
        defmt::error!("start failed: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }

    let mut steps = 0;
    while shared.heartbeat() < 1 && steps < WAIT_STEPS {
        if shared.decoded_state() == Some(LpState::Fault) {
            break;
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
    }

    let _ = writeln!(
        serial,
        "LP_TOUCH_DATE {:#x}, channels {:#x}, baselines {} / {} (threshold {} / {})",
        shared.slot(0),
        shared.slot(1),
        shared.slot(2),
        shared.slot(3),
        shared.slot(4),
        shared.slot(5)
    );
    let _ = writeln!(
        serial,
        "analogue path: pad reads {}, internal capacitor 4 reads {}",
        shared.slot(15),
        shared.slot(16)
    );
    let _ = writeln!(serial, "touch GPIO6 and watch `active` follow");

    let mut last_presses = 0;
    let mut last_scans = 0;
    loop {
        delay::delay_ms(100);
        let scans = shared.slot(6);
        let presses = shared.slot(8);
        if scans != last_scans || presses != last_presses {
            let _ = writeln!(
                serial,
                "scans {scans:6}, active {:#06x}, presses {presses:3} | ch5 {} (max rise {}, min {})",
                shared.slot(7),
                shared.slot(9),
                shared.slot(11),
                shared.slot(13)
            );
            if presses != last_presses {
                let _ = writeln!(serial, "  << touch detected, press #{presses} >>");
            }
            last_scans = scans;
            last_presses = presses;
        }
    }
}
