//! Deep sleep on the HP core.
//!
//! Unlike [`light_sleep`], which returns from the call, deep sleep cuts the HP
//! domain: the CPU, its memories and every peripheral lose power, and the wake
//! restarts the chip from the bootloader. Only the always-on domain survives —
//! the PMU, the RTC timer, LP SRAM and the LP pads — which is why the wake-up
//! cause is still there to read in the next run.
//!
//! The first run arms the RTC timer, prints why it is about to vanish and
//! enters the sleep. The next run finds `Wakeup::TIMER0` as the wake cause and
//! reports it instead of sleeping again.
//!
//! The sleep powers every digital domain down. The RTC watchdog is left running
//! so a sleep that never wakes ends in a reset instead of a stopped chip; the
//! driver's `# Status` section explains what the state machine needs for this to
//! complete.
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
    // moment to open the port after the chip restarts: without this the report
    // below is lost and a run that never wakes leaves nothing behind. Bounded on
    // purpose — a spin long enough for the host to attach is longer than the
    // watchdogs allow, and it is the sleep that should be long, not the wait.
    delay::delay_ms(300);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);

    // A sleep is a number of LP ticks, and an RC oscillator is not exactly the
    // frequency its nameplate says: measuring it against the crystal is what
    // makes "two seconds" two seconds.
    clocks.calibrate_lp_slow(dp.TIMG0);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    // The run before this one armed the RTC watchdog, and its configuration
    // lives in the always-on domain, so it is still counting. Take it down
    // before anything else: both the report below and the wait for a host take
    // longer than its timeout.
    disarm_rtc_watchdog();

    // The wake status is read-only and lives in the always-on domain, so it also
    // still holds whatever the last *light* sleep in this power session
    // returned. `LP_STORE8[0]` is the bit `Pmu::deep_sleep` sets, and that the
    // ROM reads, to ask for the deep-sleep wake path: only a real sleep wake
    // left it behind, so it is what makes the status trustworthy here.
    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };
    let woke_from_deep_sleep = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);
    // The USB Serial/JTAG device goes off the bus with the sleep, so the host
    // only starts reading again a moment after the wake, and the console drops
    // whatever it cannot hand over in the meantime.
    if woke_from_deep_sleep {
        delay::delay_ms(1_500);
    }
    let cause = if woke_from_deep_sleep {
        pmu.wake_cause()
    } else {
        Wakeup::NONE
    };

    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {:#x}, PMU state {:#x}",
        reset_reason(Cpu::ProCpu),
        cause.bits(),
        pmu.main_state()
    );

    // The watchdog reset that ended a sleep which never woke: stop here rather
    // than sleeping again, so the report stays readable.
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
    // reset rather than in a stopped chip.
    arm_rtc_watchdog(pmu.slow_hz() * 5);
    let _ = writeln!(
        serial,
        "deep sleeping {SLEEP_US} us from state {:#x}; the chip restarts on the wake",
        pmu.main_state()
    );
    pmu.deep_sleep(Wakeup::TIMER0, DeepSleep::new().keep_watchdog_running());
}

/// Stops the RTC watchdog left armed by the run before this one.
fn disarm_rtc_watchdog() {
    use esp32p4_hal::pac::LP_WDT;

    // SAFETY: a fixed MMIO block; the sequence is the vendor HAL's
    // `wdt_hal_write_protect_disable` + `wdt_hal_disable` +
    // `wdt_hal_write_protect_enable`.
    unsafe {
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.config0.modify_bits(|v| v & !(1 << 31));
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
    }
}

/// Arms the RTC watchdog to reset the chip after `ticks` LP slow-clock ticks.
///
/// Deep sleep is the one mode the core never returns from, so the watchdog is
/// the only way back from a sleep that never wakes — and the reset it produces
/// leaves the PMU's record of the attempt behind, which is what makes a failed
/// sleep debuggable at all. It only counts if the always-on domain has a clock,
/// which is what [`Pmu::deep_sleep`] arranges before it powers the crystal down.
fn arm_rtc_watchdog(ticks: u32) {
    use esp32p4_hal::pac::{LP_AON_CLKRST, LP_WDT};

    // SAFETY: a fixed MMIO block, and the register writes are the sequence the
    // vendor HAL uses (`wdt_hal_init` + `wdt_hal_config_stage`).
    unsafe {
        // The reset line has to be released before the block answers.
        (&*LP_AON_CLKRST::PTR)
            .lp_aonclkrst_lp_rst_en
            .modify_bits(|v| {
                v & !esp32p4_hal::pac::lp_aon_clkrst::LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_WDT
            });
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.date
            .modify_bits(|v| v | esp32p4_hal::pac::lp_wdt::Date::CLK_EN);
        // Stage 0 resets the whole system, which is the strongest action the
        // RTC watchdog has on this chip (`RTC_WDT_STG0` = 4): anything less
        // leaves the LP domain — and the PMU state machine inside it — as it
        // was, so a sleep that got stuck stays stuck. `PAUSE_IN_SLP` (bit 9)
        // stays clear so the counter keeps going through the sleep.
        //
        // Stage 0's hold value is multiplied by an eFuse-selected factor
        // (`WDT_DELAY_SEL`), so the real timeout is `ticks << (1 + sel)`: the
        // five seconds below are a floor, not a bound.
        let wdt_en = 1 << 31;
        let stg0_reset_system = 4 << 28;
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
