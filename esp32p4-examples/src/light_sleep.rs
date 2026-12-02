//! Light sleep on the HP core.
//!
//! Three things, in order:
//!
//! 1. the `RTC_TIMER` counts at the LP slow clock, and its comparator 0 fires
//!    when armed — the timer is the wake-up source used below;
//! 2. two timed sleeps: the first keeps the crystal up, the second lets the
//!    state machine power the crystal and the PLLs down, which also exercises
//!    the driver's wake-up restore;
//! 3. the wake-up cause of each, then a heartbeat. The console re-enumerates
//!    across a sleep, so reopen the serial port to see what comes after it.
//!
//! ```text
//! cargo run --bin light_sleep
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
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// How long the timed sleep should last.
const SLEEP_US: u64 = 100_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    // The console drops whatever it cannot hand over, and the host takes a
    // moment to open the port after the chip resets: without this the log below
    // is lost and a run that never wakes leaves nothing behind.
    delay::delay_ms(300);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);

    // A sleep is a number of LP ticks, and an RC oscillator is not exactly the
    // frequency its nameplate says: measuring it against the crystal is what
    // makes "two seconds" two seconds.
    clocks.calibrate_lp_slow(dp.TIMG0);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    let _ = writeln!(
        serial,
        "LP_SLOW_CLK {} Hz (timer counts it as {} Hz), LP_FAST_CLK {:?} {} Hz, PMU state {:#x}",
        pmu.slow_hz(),
        pmu.timer_hz(),
        clocks.lp_fast_source(),
        clocks.lp_fast_hz(),
        pmu.main_state()
    );
    let _ = writeln!(
        serial,
        "reset reason {:?}, wake cause {:#x}",
        reset_reason(Cpu::ProCpu),
        pmu.wake_cause().bits()
    );

    // ── The RTC timer ──────────────────────────────────────────────────────
    let t0 = pmu.timer_ticks();
    delay::delay_ms(100);
    let t1 = pmu.timer_ticks();
    let _ = writeln!(
        serial,
        "RTC timer counted {} ticks in 100 ms ({} Hz)",
        t1 - t0,
        (t1 - t0) * 10
    );

    pmu.wakeup_timer(50_000);
    let armed = delay::micros();
    let mut fired = false;
    while delay::micros() - armed < 500_000 {
        if pmu.timer_fired() {
            fired = true;
            break;
        }
    }
    let _ = writeln!(
        serial,
        "comparator 0 fired: {fired} after {} us",
        delay::micros() - armed
    );

    // ── The sleep ──────────────────────────────────────────────────────────
    pmu.wakeup_timer(SLEEP_US);
    let _ = writeln!(
        serial,
        "sleeping {SLEEP_US} us from state {:#x}, armed {:#x}",
        pmu.main_state(),
        Wakeup::TIMER0.bits()
    );

    let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new().keep_xtal());
    let _ = writeln!(
        serial,
        "woke with cause {:#x}, state {:#x}",
        cause.bits(),
        pmu.main_state()
    );
    assert!(
        cause.contains(Wakeup::TIMER0),
        "the timer was the only armed source"
    );

    // ── The same sleep with everything the state machine wants to power down ─
    pmu.wakeup_timer(SLEEP_US);
    let _ = writeln!(serial, "sleeping again, crystal and PLLs down");
    let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new());
    let _ = writeln!(
        serial,
        "woke with cause {:#x}, state {:#x}",
        cause.bits(),
        pmu.main_state()
    );
    assert!(
        cause.contains(Wakeup::TIMER0),
        "the timer was the only armed source"
    );

    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        let _ = writeln!(
            serial,
            "alive {beat}, wake cause {:#x}, state {:#x}",
            pmu.wake_cause().bits(),
            pmu.main_state()
        );
        delay::delay_ms(1_000);
    }
}
