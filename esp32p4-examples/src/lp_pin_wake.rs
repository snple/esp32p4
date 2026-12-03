//! Deep sleep ended by a *real* LP pin level, on a pad past the low byte.
//!
//! The HP core configures LP pad GPIO8 as an output the LP core can drive, arms
//! `Wakeup::EXT_IO` on it at the high level, starts an LP image and sleeps. The
//! image waits half a second and drives the pad high; the wake logic compares the
//! pad's level while the HP domain is gone, and that level change ends the sleep.
//!
//! The pad is deliberately GPIO8: `EXT_IO` has one bit per LP pad and the
//! driver's bitmap is a `u16`, so a pad above 7 exercises the widened mask and
//! shows up as `pins 0x100` rather than `0x1`.
//!
//! An RTC-timer wake is armed as well, so a pad that never moves ends in a
//! report instead of a board that never comes back — the RTC watchdog has never
//! been observed to fire in a deep sleep on this die.
//!
//! The console re-enumerates across the sleep, so the report below is printed by
//! the boot *after* the wake and the host has to attach first; run it under
//! `espflash monitor` and expect the "connecting" line before the report.
//!
//! ```text
//! cargo run --release --bin lp_pin_wake
//! -->
//! deep sleeping on pad 8 at the high level; the LP core drives it in 500 ms
//! reset Some(CorePmuPowerDown), wake cause 0x1000, pins 0x100 — the pad woke it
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
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_WAKE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_pin_wake.elf"));

/// The pad the LP core drives, and the bit `EXT_IO` watches.
const PIN: u8 = 8;
/// How long the LP core waits before it moves the pad.
const WAKE_DELAY_MS: u32 = 500;
/// Escape hatch: how long the timer is given before it ends the sleep itself.
const FALLBACK_SECONDS: u32 = 5;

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

    // `Pmu::deep_sleep` leaves a bit in `LP_STORE8` (the word the ROM reads to
    // recognise the deep-sleep wake path); only a real sleep wake set it, so it
    // is what makes the status registers below trustworthy.
    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };
    let woke = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);
    if woke {
        report_wake(&shared, &mut serial);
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

    // Level-triggered on the high level: the pad is low now, so the level change
    // the LP core makes is what ends the sleep.
    pmu.wakeup_pins(1 << PIN, 1 << PIN);
    pmu.wakeup_timer(u64::from(FALLBACK_SECONDS) * 1_000_000);
    let _ = writeln!(
        serial,
        "deep sleeping on pad {PIN} at the high level; the LP core drives it in {WAKE_DELAY_MS} ms"
    );
    delay::delay_ms(300);
    shared.set_arg0(pmu.timer_hz() / 1_000 * WAKE_DELAY_MS);
    shared.set_arg1(1 << PIN);
    pmu.deep_sleep(Wakeup::EXT_IO | Wakeup::TIMER0, DeepSleep::new());
}

fn report_wake(shared: &LpShared, serial: &mut UsbSerialJtag) {
    let pmu = unsafe { &*esp32p4_hal::pac::PMU::PTR };
    let cause = pmu.slp_wakeup_status0.read_bits()
        & esp32p4_hal::pac::pmu::SlpWakeupStatus0::WAKEUP_CAUSE_MASK;
    let pins = pmu.ext_wakeup_st.read_bits() as u16;
    let by_pad = cause & Wakeup::EXT_IO.bits() != 0 && pins == 1 << PIN;
    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {cause:#x}, pins {pins:#x} — {}",
        reset_reason(Cpu::ProCpu),
        if by_pad {
            "the pad woke it"
        } else {
            "FAIL: the timer ended it"
        }
    );
    let _ = writeln!(
        serial,
        "the LP core drove pad {PIN} high after {} ticks",
        shared.slot(2)
    );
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
