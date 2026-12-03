//! Deep sleep ended by a *real* LP pin edge.
//!
//! The HP core configures LP pad GPIO0 as an output the LP core can drive, arms
//! `Wakeup::EXT_IO` on it at the high level, starts an LP image and sleeps. The
//! image waits half a second and drives the pad high; the wake logic compares the
//! pad's level while the HP domain is gone, and that edge ends the sleep.
//!
//! The earlier `deep_sleep` runs armed `EXT_IO` but nothing ever moved a pin, so
//! this closes the one wake source that had only been proven "armed".
//!
//! ```text
//! cargo run --bin lp_pin_wake
//! -->
//! reset Some(PowerDown), wake cause 0x1000, pins 0x1
//! the LP core drove pad 0 high after 68000 ticks
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::lp_gpio;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{DeepSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, ResetReason, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_WAKE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_pin_wake.elf"));

/// The pad the LP core drives, and the one `EXT_IO` watches.
const PIN: u8 = 0;
/// How long the LP core waits before it moves the pad.
const WAKE_DELAY_MS: u32 = 500;
const WATCHDOG_SECONDS: u32 = 5;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    open_lp_sram(&dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    disarm_rtc_watchdog();

    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };
    let woke = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);
    let reset = reset_reason(Cpu::ProCpu);
    if woke || reset == Some(ResetReason::SysRwdg) {
        report_wake(dp.PMU, dp.LP_TIMER, &clocks, &shared, &mut serial);
    }

    // The pad the wake logic watches: an LP output, starting low.
    lp_gpio::arm_wakeup_output(PIN);

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        clocks.lp(),
        Config {
            clock: LpClockSource::RcFast,
            ..Config::default()
        },
    );
    if let Err(error) = lp.load_elf(LP_WAKE) {
        let _ = writeln!(serial, "lp: load failed: {error:?}");
        park();
    }
    if let Err(error) = lp.start() {
        let _ = writeln!(serial, "lp: start failed: {error:?}");
        park();
    }
    let (_, _, pmu_regs) = lp.release();
    let pmu = Pmu::init(pmu_regs, dp.LP_TIMER, &clocks);

    // Level-triggered on the high level: the pad is low now, so the edge the LP
    // core makes is what ends the sleep.
    pmu.wakeup_pins(1 << PIN, 1 << PIN);
    arm_rtc_watchdog(pmu.timer_hz().saturating_mul(WATCHDOG_SECONDS));
    let _ = writeln!(
        serial,
        "deep sleeping on pad {PIN} at the high level; the LP core drives it in {WAKE_DELAY_MS} ms"
    );
    delay::delay_ms(300);
    shared.set_arg0(pmu.timer_hz() / 1_000 * WAKE_DELAY_MS);
    pmu.deep_sleep(Wakeup::EXT_IO, DeepSleep::new().keep_watchdog_running());
}

fn report_wake(
    pmu_block: esp32p4_hal::pac::PMU,
    timer: esp32p4_hal::pac::LP_TIMER,
    clocks: &ClockTree,
    shared: &LpShared,
    serial: &mut UsbSerialJtag,
) -> ! {
    let pmu = Pmu::init(pmu_block, timer, clocks);
    delay::delay_ms(1_500);
    let cause = pmu.wake_cause();
    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {:#x}, pins {:#x}",
        reset_reason(Cpu::ProCpu),
        cause.bits(),
        pmu.pins_woken()
    );
    if reset_reason(Cpu::ProCpu) == Some(ResetReason::SysRwdg) {
        let _ = writeln!(serial, "the watchdog ended it: the pad was never driven");
        park();
    }
    let _ = writeln!(
        serial,
        "the LP core drove pad {PIN} high after {} ticks",
        shared.slot(2)
    );
    park();
}

fn park() -> ! {
    loop {
        delay::delay_ms(1_000);
    }
}

fn open_lp_sram(clkrst: &esp32p4_hal::pac::LP_AON_CLKRST) {
    clkrst
        .lp_aonclkrst_lp_clk_en
        .set_lp_aonclkrst_ck_en_lp_ram();
    clkrst
        .lp_aonclkrst_lpmem_force
        .set_lp_aonclkrst_lpmem_clk_force_on();
    clkrst
        .lp_aonclkrst_lp_rst_en
        .clr_lp_aonclkrst_rst_en_lp_ram();
}

fn disarm_rtc_watchdog() {
    use esp32p4_hal::pac::LP_WDT;

    unsafe {
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.config0.modify_bits(|v| v & !(1 << 31));
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
    }
}

fn arm_rtc_watchdog(ticks: u32) {
    use esp32p4_hal::pac::{LP_AON_CLKRST, LP_WDT};

    unsafe {
        (&*LP_AON_CLKRST::PTR)
            .lp_aonclkrst_lp_rst_en
            .modify_bits(|v| {
                v & !esp32p4_hal::pac::lp_aon_clkrst::LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_WDT
            });
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.date
            .modify_bits(|v| v | esp32p4_hal::pac::lp_wdt::Date::CLK_EN);
        wdt.config0
            .write_bits((1 << 31) | (3 << 28) | (3 << 13) | (1 << 11) | (1 << 10));
        // The hold value counts at 1/2^(1 + `EFUSE_WDT_DELAY_SEL`) of the slow clock
        // (TRM: `startup_timeout = value * 2^(sel+1)`; this die has sel = 0).
        wdt.config1.write_bits(ticks >> 1);
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
        wdt.feed.write_bits(esp32p4_hal::pac::lp_wdt::Feed::FEED);
    }
}
