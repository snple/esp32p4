//! Runs the LP ADC image and checks what it measured.
//!
//! The ADC channels are HP pads, so the levels are set from the HP side: a
//! digital output is the only thing strong enough for the SAR's sample window
//! on this chip. Before starting the image GPIO16 (ADC1 ch0) and GPIO18
//! (ADC1 ch2) are low, GPIO17 (ADC1 ch1) is high, GPIO49 (ADC2 ch0) is high
//! and GPIO50 (ADC2 ch1) is low.
//!
//! 1. **one-shot** — the image reads those five channels at 12 dB;
//! 2. **threshold monitor** — the image arms the monitor on GPIO16 and says so
//!    through slot 10; this side then toggles GPIO16 at about 1 kHz until the
//!    image finishes, so the monitor trips in both directions;
//! 3. **disarm** — after stopping the monitor the count must stop moving even
//!    though the pad keeps toggling.
//!
//! Results are written as plain text to the USB Serial/JTAG port, not through
//! `defmt`: the port re-enumerates on this board and the frame decoder loses
//! sync, while text lines survive a lost chunk.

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
use esp32p4_lp::{Config, LpCore, LpState};

const LP_ADC: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_adc.elf"));

/// ADC1 channel 0; also the monitor channel and the pad that gets toggled.
const ADC1_LOW_PIN: u32 = 16;
/// ADC1 channel 1, driven high.
const ADC1_HIGH_PIN: u32 = 17;
/// ADC1 channel 2, driven low.
const ADC1_LOW2_PIN: u32 = 18;
/// ADC2 channel 0, driven high.
const ADC2_HIGH_PIN: u32 = 49;
/// ADC2 channel 1, driven low.
const ADC2_LOW_PIN: u32 = 50;

/// Half period of the toggled pad, i.e. about 1 kHz.
const TOGGLE_US: u32 = 500;
/// How long to wait for the image to arm the monitor, in 10 µs steps.
const ARM_STEPS: u32 = 100_000;
/// How long to toggle, in toggles: about five seconds.
const TOGGLE_LIMIT: u32 = 5_000;

/// One run of results.
#[derive(Clone, Copy)]
struct Report {
    adc1_low: u32,
    adc1_high: u32,
    adc1_low2: u32,
    adc2_high: u32,
    adc2_low: u32,
    monitor_last: u32,
    wakes: u32,
    above: u32,
    below: u32,
    at_disarm: u32,
    after_disarm: u32,
    clock: u32,
    interrupts: u32,
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    // Give the host time to attach before the first write: the console drops
    // whatever it sends while nobody is reading, and without this delay the
    // whole report is lost.
    delay::delay_ms(1_500);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    // The LP ADC's bus clock, the eFuse clock the trim lookup needs, and the
    // clocks under the peripheral's own dividers.
    let peri = &dp.LP_PERI;
    peri.clk_en.set_ck_en_lp_adc();
    peri.clk_en.set_ck_en_lp_efuse();
    peri.clk_en.set_ck_en_lp_intr();
    let aon = &dp.LP_AON_CLKRST.lp_aonclkrst_lp_clk_po_en;
    aon.set_lp_aonclkrst_clk_lp_bus_oen();
    aon.set_lp_aonclkrst_clk_fast_oen();
    aon.set_lp_aonclkrst_clk_aon_fast_oen();
    aon.set_lp_aonclkrst_clk_slow_oen();
    aon.set_lp_aonclkrst_clk_aon_slow_oen();

    // `PMU_XPD_PERIF_I2C`: the SAR comparators and their trim registers.
    dp.PMU.rf_pwc.clr_perif_i2c_rstb();
    delay::delay_us(1);
    dp.PMU.rf_pwc.set_xpd_perif_i2c();
    delay::delay_us(1);
    dp.PMU.rf_pwc.set_perif_i2c_rstb();

    let mut monitor_pad = pins.pin::<ADC1_LOW_PIN>();
    monitor_pad.into_output();
    monitor_pad.set_low();
    let mut adc1_high = pins.pin::<ADC1_HIGH_PIN>();
    adc1_high.into_output();
    adc1_high.set_high();
    let mut adc1_low2 = pins.pin::<ADC1_LOW2_PIN>();
    adc1_low2.into_output();
    adc1_low2.set_low();
    let mut adc2_high = pins.pin::<ADC2_HIGH_PIN>();
    adc2_high.into_output();
    adc2_high.set_high();
    let mut adc2_low = pins.pin::<ADC2_LOW_PIN>();
    adc2_low.into_output();
    adc2_low.set_low();

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        &dp.LP_AON_CLKRST,
        Config::default(),
    );
    if let Err(error) = lp.load_elf(LP_ADC) {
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
    while shared.slot(10) == 0 && shared.result() == 0 && steps < ARM_STEPS {
        if shared.decoded_state() == Some(LpState::Fault) {
            break;
        }
        steps += 1;
        delay::delay_us(10);
    }
    let armed = shared.slot(10) != 0;

    let mut toggles = 0;
    while shared.result() == 0 && toggles < TOGGLE_LIMIT {
        if shared.decoded_state() == Some(LpState::Fault) {
            break;
        }
        monitor_pad.set_high();
        delay::delay_us(TOGGLE_US);
        monitor_pad.set_low();
        delay::delay_us(TOGGLE_US);
        toggles += 1;
    }
    monitor_pad.set_low();

    let report = Report {
        adc1_low: shared.slot(0),
        adc1_high: shared.slot(1),
        adc1_low2: shared.slot(2),
        adc2_high: shared.slot(3),
        adc2_low: shared.slot(4),
        monitor_last: shared.slot(5),
        wakes: shared.slot(6),
        above: shared.slot(7),
        below: shared.slot(8),
        at_disarm: shared.slot(9),
        after_disarm: shared.slot(11),
        clock: shared.slot(12),
        interrupts: shared.slot(13),
    };
    let fault = shared.decoded_state() == Some(LpState::Fault);
    let finished = shared.result() != 0;
    let heartbeat = shared.heartbeat();
    let state = shared.decoded_state();

    let mut iteration = 0;
    loop {
        let _ = writeln!(
            serial,
            "run {iteration} armed {armed} finished {finished} fault {fault} hb {heartbeat} state {state:?} toggles {toggles}"
        );
        let _ = writeln!(
            serial,
            "  oneshot ch0 {} ch1 {} ch2 {} adc2 {} {} monitor_last {} clock {}",
            report.adc1_low,
            report.adc1_high,
            report.adc1_low2,
            report.adc2_high,
            report.adc2_low,
            report.monitor_last,
            report.clock
        );
        let _ = writeln!(
            serial,
            "  monitor wakes {} above {} below {} disarm {} later {} irq {:#010x}",
            report.wakes,
            report.above,
            report.below,
            report.at_disarm,
            report.after_disarm,
            report.interrupts
        );
        let _ = writeln!(
            serial,
            "  checks low {} high {} low2 {} a2high {} a2low {} wakes {} edges {} disarm {}",
            report.adc1_low < 100,
            report.adc1_high > 3_000,
            report.adc1_low2 < 100,
            report.adc2_high > 3_000,
            report.adc2_low < 100,
            report.wakes >= 50,
            report.above > 0 && report.below > 0,
            report.after_disarm == report.at_disarm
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
