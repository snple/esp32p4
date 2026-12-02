//! A firmware whose whole job is to be measured.
//!
//! It spends almost all of its time asleep and prints one short line per wake, so
//! the average current a meter shows is the sleep current itself. A cycle costs
//! about four seconds on top of the sleep — boot, clock tree, one line of
//! console — which is under 17% at [`SLEEP_US`] of 20 s. Raise it for a cleaner
//! average.
//!
//! [`MODE`] picks what to measure:
//!
//! | `MODE` | what the chip does |
//! |--------|--------------------|
//! | [`Mode::CutDomains`] | deep sleep, every digital domain powered down — the real thing |
//! | [`Mode::KeepDomains`] | deep sleep that only gates clocks and stalls the core (`HP_SLEEP`) |
//! | [`Mode::Light`] | light sleep with the crystal and the PLLs off, returning in place |
//! | [`Mode::Awake`] | never sleeps: the reference for what the board draws awake |
//!
//! How to measure, with the board on USB:
//!
//! - A USB power meter between the host and the board reads the board totals,
//!   which is what matters for a battery-powered product.
//! - For the chip's own share, break the 3V3 rail and put a multimeter in
//!   series, or use a Joulescope-class instrument.
//! - `Awake` first, to know the floor the board adds, then `CutDomains`.
//! - For the sleep floor alone, set [`SLEEP_US`] to an hour: every reading taken
//!   in the first minutes is then the sleep state and nothing else.
//!
//! Each wake prints one line with the reset reason and the wake cause, so a
//! reading can be matched with the interval it came from. The RTC watchdog is
//! paused through the deep sleeps so nothing resets the chip in the middle of a
//! window; a build that hangs needs a manual reset.
//!
//! ```text
//! cargo run --bin sleep_current            # measure CutDomains
//! ```
//!
//! Change [`MODE`] and rebuild for another configuration.
//!
//! **Unplug the console before taking a reading**, and stop anything on the host
//! that opens serial ports by itself — a modem manager probing `ttyACM` asserts
//! the control lines and resets the chip over the interface.
//! A host attached to USB
//! Serial/JTAG resets the chip over the interface (`rst:0x17`) whenever it opens
//! the port, and the port disappears on every sleep, so a monitor reconnecting
//! in a loop cuts the sleeps short — measured, and the reason a reading taken
//! with a terminal open is meaningless. Flash the build, then close the monitor
//! and the port; the board keeps sleeping and waking on its own timer.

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
use esp32p4_hal::pmu::{DeepSleep, LightSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, ResetReason, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// How long each sleep lasts. A cycle costs about four extra seconds of boot and
/// console time, so the longer this is the closer the average sits to the sleep
/// current; 60 s puts the awake part under 7%.
const SLEEP_US: u64 = 20_000_000;
const MODE: Mode = Mode::CutDomains;

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum Mode {
    CutDomains,
    KeepDomains,
    Light,
    Awake,
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    // No wait for the host here: a spin loop long enough for a host to attach
    // takes longer than the watchdogs allow, and this firmware is measured, not
    // watched. Anything printed before the host opens the port is dropped, which
    // is why only the first line after a flash usually shows up.

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    let reset = reset_reason(Cpu::ProCpu);
    let woke = reset == Some(ResetReason::CorePmuPowerDown);

    let _ = writeln!(
        serial,
        "{}: reset {:?}, wake cause {:#x}, slow clock {} Hz",
        mode_name(),
        reset,
        if woke { pmu.wake_cause().bits() } else { 0 },
        pmu.slow_hz(),
    );

    if !woke && MODE != Mode::Awake {
        let _ = writeln!(
            serial,
            "sleeping {} ms at a time; measure the average current now",
            SLEEP_US / 1_000
        );
    }
    // Give the console time to hand the line over before the domain goes away.
    delay::delay_ms(150);

    match MODE {
        Mode::Awake => loop {
            delay::delay_ms(1_000);
        },
        Mode::Light => loop {
            pmu.wakeup_timer(SLEEP_US);
            pmu.light_sleep(Wakeup::TIMER0, LightSleep::new().keep_watchdog_running());
            let _ = writeln!(serial, "light sleep returned, still running");
            delay::delay_ms(150);
        },
        Mode::CutDomains | Mode::KeepDomains => {
            // The RTC watchdog stays paused for the sleep: a measurement window
            // with a reset in the middle of it is useless. The startup code has
            // already left the watchdogs off, so nothing counts during the
            // window; a build that hangs then needs a manual reset.
            pmu.wakeup_timer(SLEEP_US);
            let mut deep = DeepSleep::new();
            if MODE == Mode::KeepDomains {
                deep = deep.keep_hp_domains();
            }
            pmu.deep_sleep(Wakeup::TIMER0, deep)
        }
    }
}

fn mode_name() -> &'static str {
    match MODE {
        Mode::CutDomains => "deep, domains cut",
        Mode::KeepDomains => "deep, domains kept",
        Mode::Light => "light",
        Mode::Awake => "awake",
    }
}
