//! Deep sleep with the RTC watchdog as the way back.
//!
//! The RTC watchdog (`LP_WDT`, the "RWDT") is what a sleep that never wakes
//! should end in. It lives in the LP peripheral domain, so a plain deep sleep
//! takes it down with `PD_LP_PERI` and it never fires — which is why it looked
//! broken for so long. The recipe is therefore three things at once:
//!
//! - arm it: stage 0 = `RESET_SYSTEM`, hold value `ticks >> (1 + EFUSE_WDT_DELAY_SEL)`;
//! - `DeepSleep::with_lp_peripherals()` so its domain stays powered;
//! - `DeepSleep::keep_watchdog_running()` so the PMU does not pause it.
//!
//! Measured: it resets the chip a second after the sleep starts, with
//! `rst:0x9 HP_SYS_LP_WDT_RESET` — `ResetReason::CoreRwdg` in this HAL (the
//! ROM's table calls 0x9 "HP system reset from LP watchdog"; 0x10 is the
//! chip-wide one).
//!
//! A watchdog reset is an *HP system* reset, so the LP domain and the counting
//! watchdog survive it. That is why the watchdog is disarmed first thing in
//! `main`: left armed, it fires again while the boot is still printing and the
//! chip never gets anywhere.
//!
//! `Wakeup::TIMER0` is armed as well, longer than the watchdog, so a round where
//! the watchdog does not fire still ends in a report instead of a board that
//! never comes back.
//!
//! ```text
//! cargo run --release --bin wdt_sleep
//! -->
//! RWDT armed for 1000 ms (config1 68000); sleeping with `Wakeup::TIMER0` at 5000 ms
//! ```
//!
//! The reset is also visible in the ROM's own banner, which runs before anything
//! of ours: `rst:0x9 (HP_SYS_LP_WDT_RESET)`.
//!
//! The verdict then waits for a reader (`UsbSerialJtag::wait_for_host`) before it
//! is printed. Without that it would be dropped: the boot after the reset runs
//! while nobody has the port open, and a byte written then is lost at the first
//! write (`SERIAL_IN_EP_DATA_FREE` reads 0 without a host). With it, the line
//! appears the moment `espflash monitor` or `cat /dev/ttyACM0` attaches.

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

/// Watchdog timeout, in milliseconds of LP slow clock.
const WDT_MS: u64 = 1_000;
/// Timer escape hatch, in milliseconds. Longer than the watchdog on purpose.
const TIMER_MS: u64 = 5_000;

/// The RTC watchdog's register block, and the two words the arming sequence
/// needs. The driver has no wrapper for it yet: nothing else in this
/// repository arms the RWDT.
const LP_WDT: usize = 0x5011_6000;
const WDT_WPROTECT: usize = LP_WDT + 0x18;
#[allow(clippy::identity_op)]
const WDT_CONFIG0: usize = LP_WDT + 0x00;
const WDT_CONFIG1: usize = LP_WDT + 0x04;
const WDT_FEED: usize = LP_WDT + 0x14;
/// `LP_AON_CLKRST.LP_RST_EN`, whose `RST_EN_LP_WDT` bit holds the block in reset.
const LP_AON_CLKRST_LP_RST_EN: usize = 0x5011_1000 + 0x00c;
const RST_EN_LP_WDT: u32 = 1 << 6;

#[main]
fn main() -> ! {
    // Before anything slow: see the note at the top about the reset leaving the
    // watchdog counting.
    disarm_watchdog();

    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);
    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {:#x}",
        reset_reason(Cpu::ProCpu),
        pmu.wake_cause().bits()
    );

    // A watchdog reset does not clear the PMU's cause register, so the cause
    // alone cannot tell the two rounds apart; the reset reason can.
    let verdict = match reset_reason(Cpu::ProCpu) {
        Some(ResetReason::CoreRwdg) | Some(ResetReason::CpuRwdg) | Some(ResetReason::SysRwdg) => {
            "the watchdog reset the system"
        }
        Some(ResetReason::CorePmuPowerDown) => {
            "FAIL: the timer ended the sleep, the watchdog never fired"
        }
        _ => "",
    };
    if !verdict.is_empty() {
        // A line written while no host has the port open is dropped at its
        // first byte, and the boot after a watchdog reset is exactly when nobody
        // has reattached yet. Wait for a reader instead of printing into the
        // void — this example has nothing else to do.
        serial.wait_for_host();
        let _ = writeln!(serial, "{verdict}");
        loop {
            delay::delay_ms(1_000);
        }
    }

    pmu.wakeup_timer(TIMER_MS * 1_000);
    arm_watchdog(pmu.timer_hz() / 1_000 * WDT_MS as u32);
    let _ = writeln!(
        serial,
        "RWDT armed for {WDT_MS} ms (config1 {}); sleeping with `Wakeup::TIMER0` at {TIMER_MS} ms",
        peek(WDT_CONFIG1)
    );
    delay::delay_ms(200);
    pmu.deep_sleep(
        Wakeup::TIMER0,
        DeepSleep::new()
            .with_lp_peripherals()
            .keep_watchdog_running(),
    );
}

/// Stops the watchdog the boot before this one may have left counting.
fn disarm_watchdog() {
    // SAFETY: fixed MMIO blocks; the sequence is the vendor HAL's
    // `wdt_hal_write_protect_disable` + `wdt_hal_disable` + protect again.
    poke(WDT_WPROTECT, 0x50d8_3aa1);
    poke(WDT_CONFIG0, 0);
    poke(WDT_WPROTECT, 0);
    poke(WDT_FEED, 1);
}

/// Arms the RTC watchdog for `ticks` LP slow-clock ticks, stage 0 resetting the
/// whole HP system in 3.2 µs — ESP-IDF's `wdt_hal_init` + `wdt_hal_config_stage`
/// + `wdt_hal_enable`, in that order.
fn arm_watchdog(ticks: u32) {
    // SAFETY: fixed MMIO blocks, and the sequence is the vendor HAL's.
    unsafe {
        // The reset line has to be released before the block answers.
        let rst = LP_AON_CLKRST_LP_RST_EN as *mut u32;
        rst.write_volatile(rst.read_volatile() & !RST_EN_LP_WDT);
    }
    poke(WDT_WPROTECT, 0x50d8_3aa1);
    // Everything off first, so the stages below start from a known state.
    poke(WDT_CONFIG0, 0);
    poke(WDT_CONFIG1, 0);
    poke(WDT_FEED, 1);
    poke(
        WDT_CONFIG0,
        (1 << 31)    // WDT_EN
            | (3 << 28) // STG0 = RESET_SYSTEM
            | (7 << 13) // SYS_RESET_LENGTH = 3.2 µs
            | (1 << 11) // PROCPU_RESET_EN
            | (1 << 10), // APPCPU_RESET_EN
    );
    // `T_hold0 = HOLD << (EFUSE_WDT_DELAY_SEL + 1)` (TRM 19); this die's eFuse
    // reads zero in both RD_REPEAT_DATA0 and RD_REPEAT_DATA1.
    poke(WDT_CONFIG1, ticks >> 1);
    poke(WDT_WPROTECT, 0);
    poke(WDT_FEED, 1);
}

fn peek(address: usize) -> u32 {
    // SAFETY: a fixed register.
    unsafe { (address as *const u32).read_volatile() }
}

fn poke(address: usize, value: u32) {
    // SAFETY: as above.
    unsafe { (address as *mut u32).write_volatile(value) }
}
