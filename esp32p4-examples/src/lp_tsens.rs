//! Runs the LP temperature sensor image and checks what it measured.
//!
//! The LP image reads the die temperature, arms the automatic monitor with a
//! window no reading can satisfy and counts wake interrupts, then widens the
//! window and proves the count stops. This side only opens the LP clock gates
//! the image cannot reach and prints the result as text: the USB Serial/JTAG
//! port re-enumerates on this board, and text lines survive a lost chunk while
//! `defmt` frames do not.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::{Config, LpCore, LpState};

const LP_TSENS: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_tsens.elf"));

/// How long to wait for the image, in 10 µs steps: about ten seconds.
const WAIT_STEPS: u32 = 1_000_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    // The sensor's bus clock and the interrupt aggregation; the image repeats
    // the gate write, but the gates only take from the HP side on this chip.
    let peri = &dp.LP_PERI;
    peri.clk_en.set_ck_en_lp_tsens();
    peri.clk_en.set_ck_en_lp_intr();
    let aon = &dp.LP_AON_CLKRST.lp_aonclkrst_lp_clk_po_en;
    aon.set_lp_aonclkrst_clk_lp_bus_oen();
    aon.set_lp_aonclkrst_clk_fast_oen();
    aon.set_lp_aonclkrst_clk_aon_fast_oen();
    aon.set_lp_aonclkrst_clk_slow_oen();
    aon.set_lp_aonclkrst_clk_aon_slow_oen();

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        &dp.LP_AON_CLKRST,
        Config::default(),
    );
    if let Err(error) = lp.load_elf(LP_TSENS) {
        let _ = writeln!(serial, "load failed: {error:?}");
        idle();
    }
    let shared = lp.shared();
    // LP SRAM survives a warm reset, so stale slots would look like results.
    // SAFETY: the LP core is stopped, and the window is ordinary SRAM.
    unsafe { core::ptr::write_bytes(shared.addr() as *mut u8, 0, esp32p4_lp::abi::LP_SHARED_LEN) };

    if let Err(error) = lp.start() {
        let _ = writeln!(serial, "start failed: {error:?}");
        idle();
    }

    let mut steps = 0;
    while shared.result() == 0 && steps < WAIT_STEPS {
        if shared.decoded_state() == Some(LpState::Fault) {
            break;
        }
        steps += 1;
        delay::delay_us(10);
    }

    let raw = shared.slot(0);
    let millidegrees = shared.slot(1) as i32;
    let wakes = shared.slot(2);
    let above = shared.slot(3);
    let below = shared.slot(4);
    let after = shared.slot(5);
    let interrupts = shared.slot(6);
    let sampling = shared.slot(7);
    let int_ena = shared.slot(8);
    let ctrl = shared.slot(9);
    let fault = shared.decoded_state() == Some(LpState::Fault);
    let finished = shared.result() != 0;
    let heartbeat = shared.heartbeat();
    let state = shared.decoded_state();

    let mut iteration = 0;
    loop {
        let _ = writeln!(
            serial,
            "run {iteration} finished {finished} fault {fault} hb {heartbeat} state {state:?}"
        );
        let _ = writeln!(
            serial,
            "  temperature {millidegrees} mC raw {raw}, sampling {sampling}, ctrl {ctrl:#010x}, int_ena {int_ena:#010x}"
        );
        let _ = writeln!(
            serial,
            "  monitor wakes {wakes} above {above} below {below}, after widening {after}, int_raw {interrupts:#010x}"
        );
        let _ = writeln!(
            serial,
            "  checks range {} wakes {} edges {} stops {} irq_masked {} sampling {}",
            (-40_000..=125_000).contains(&millidegrees),
            wakes >= 20,
            above + below == wakes,
            after == wakes,
            int_ena & 1 == 1,
            sampling == 1
        );
        serial.flush();
        iteration += 1;
        delay::delay_ms(1_000);
    }
}

fn idle() -> ! {
    loop {
        delay::delay_ms(2_000);
    }
}
