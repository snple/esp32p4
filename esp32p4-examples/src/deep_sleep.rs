//! Deep sleep on the HP core.
//!
//! Unlike [`light_sleep`], which returns from the call, deep sleep cuts the HP
//! domain: the CPU, its memories and every peripheral lose power, and the wake
//! restarts the chip from the bootloader. Only the always-on domain survives —
//! the PMU, the RTC timer, LP SRAM and the LP pads — which is why the wake-up
//! cause is still there to read in the next run.
//!
//! The first run arms the RTC timer, prints why it is about to vanish and
//! enters the sleep. The next run is meant to find `Wakeup::TIMER0` as the wake
//! cause and report it instead of sleeping again.
//!
//! **It does not get there yet on the ESP32-P4 v3.2 board**: the entry
//! completes and the chip stays dark, so this example currently ends with a
//! power cycle. The RTC watchdog is armed for five seconds and left unpaused so
//! that a sleep which never wakes ends in a reset rather than a stopped chip;
//! it does not fire either, which is the report the run produces. The driver's
//! `# Status` section has what has been ruled out.
//!
//! ```text
//! cargo run --bin deep_sleep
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
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{DeepSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, ResetReason, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// How long the chip should stay down.
const SLEEP_US: u64 = 2_000_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    // The console drops whatever it cannot hand over, and the host takes a
    // moment to open the port after the chip restarts: without this the log
    // below is lost and a run that never wakes leaves nothing behind.
    for _ in 0..20_000_000u32 {
        core::hint::spin_loop();
    }

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);

    let pmu = Pmu::new(dp.PMU, dp.LP_TIMER, &clocks);
    let cause = pmu.wake_cause();

    let _ = writeln!(
        serial,
        "reset reason {:?}, wake cause {:#x}, PMU state {:#x}",
        reset_reason(Cpu::ProCpu),
        cause.bits(),
        pmu.main_state()
    );

    // The watchdog reset that ends a sleep which never woke: stop here rather
    // than sleeping again, so the record below stays readable.
    if reset_reason(Cpu::ProCpu) == Some(ResetReason::SysRwdg) {
        let _ = writeln!(
            serial,
            "the watchdog ended the sleep; the state machine last reported {:#x}",
            pmu.main_state()
        );
        loop {
            delay::delay_ms(1_000);
        }
    }

    if cause.contains(Wakeup::TIMER0) {
        let _ = writeln!(serial, "restarted after deep sleep, the timer woke it");
        let mut beat = 0u32;
        loop {
            beat = beat.wrapping_add(1);
            let _ = writeln!(serial, "alive {beat}, wake cause {:#x}", cause.bits());
            delay::delay_ms(1_000);
        }
    }

    pmu.wakeup_timer(SLEEP_US);
    // Deep sleep is the one mode the core never returns from, so the RTC
    // watchdog is left counting through it: a sleep that never wakes ends in a
    // reset, and the reset carries the PMU's own record of what happened.
    arm_rtc_watchdog((pmu.slow_hz() * 5) as u32);
    let _ = writeln!(
        serial,
        "deep sleeping {SLEEP_US} us from state {:#x}; the chip restarts on the wake",
        pmu.main_state()
    );
    pmu.deep_sleep(Wakeup::TIMER0, DeepSleep::new().keep_watchdog_running());
}

/// Arms the RTC watchdog to reset the chip after `ticks` LP slow-clock ticks.
///
/// Deep sleep is the one mode the core never returns from, so the watchdog is
/// the only way back from a sleep that never wakes — and the reset it produces
/// leaves the PMU's record of the attempt behind, which is what makes a failed
/// sleep debuggable at all.
fn arm_rtc_watchdog(ticks: u32) {
    use esp32p4_hal::pac::LP_WDT;

    // SAFETY: a fixed MMIO block, and the register writes are the sequence the
    // vendor HAL uses (`wdt_hal_init` + `wdt_hal_config_stage`).
    unsafe {
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.date
            .modify_bits(|v| v | esp32p4_hal::pac::lp_wdt::Date::CLK_EN);
        // Stage 0 resets the whole chip; nothing else is staged. `PAUSE_IN_SLP`
        // stays clear so the counter keeps going through the sleep.
        let wdt_en = 1 << 31;
        let stg0_reset_system = 3 << 28;
        let sys_reset_length = 1 << 13;
        let reset_en = (1 << 11) | (1 << 10);
        wdt.config0
            .write_bits(wdt_en | stg0_reset_system | sys_reset_length | reset_en);
        wdt.config1.write_bits(ticks);
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
        wdt.feed.write_bits(esp32p4_hal::pac::lp_wdt::Feed::FEED);
    }
}
