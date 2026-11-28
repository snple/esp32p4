//! Wires both cores to their own interrupt sources: `msip` for a direct poke,
//! and one SYSTIMER comparator each.
//!
//! Three things are checked, all of them properties the new code claims:
//!
//! - `msip` self-triggering: each core raises its own software interrupt once and
//!   its handler must run exactly once. The dispatch clears the pending bit
//!   before calling the handler, so a handler that returns without acknowledging
//!   cannot re-enter — a count above one would mean it storms. Core 1 waits for
//!   its own poke to be handled before announcing itself, because `msip` is one
//!   pending bit: two raises that arrive before the handler runs collapse into a
//!   single interrupt.
//! - `msip` across cores: core 0 raises core 1's interrupt through the CLINT's
//!   other-core window, so the poke reaches the target without an interrupt
//!   matrix entry.
//! - comparators per core: core 0 runs `COMP0` at 1 ms and core 1 runs `COMP1` at
//!   2 ms, each claimed on its own core with its own handler. The counts must come
//!   out in a 2:1 ratio and neither may disturb the other.
//!
//! Every line prints `ok` or `FAIL`, and the whole set repeats once a second.
//!
//! The main loop also feeds [`Multicore::poll_reset_assist`]: while core 1 runs
//! it sits outside the chip's global reset, and an externally requested reset
//! then never completes, which is what leaves `espflash` stuck at
//! `Connecting...`. Parking core 1 as soon as the host moves the serial control
//! lines is what makes the board flashable again without the BOOT button.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use esp32p4_hal::delay;
use esp32p4_hal::interrupt::{self, CpuInterrupt, Level as InterruptLevel};
use esp32p4_hal::main;
use esp32p4_hal::multicore::{CoreId, Multicore, Stack};
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::systimer::{Alarm1, Systimer};
use esp32p4_hal::time::Duration;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Stack for core 1, in `.bss`.
static CORE1_STACK: Stack<8192> = Stack::new();

/// CPU interrupt lines the comparators are routed to, one per core.
const CORE0_ALARM_LINE: u8 = 22;
const CORE1_ALARM_LINE: u8 = 23;

/// `msip` handlers that ran, per core.
static MSIP_RUNS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Comparator handler runs, per core.
static ALARM_RUNS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Set once core 1 has installed its handlers, so core 0 can poke it safely.
static CORE1_READY: AtomicBool = AtomicBool::new(false);

/// Core 0's `msip` handler: count only. The dispatch already cleared the pending
/// bit, so returning here cannot re-enter.
fn core0_msip() {
    MSIP_RUNS[0].fetch_add(1, Ordering::Relaxed);
}

fn core1_msip() {
    MSIP_RUNS[1].fetch_add(1, Ordering::Relaxed);
}

fn core0_alarm() {
    ALARM_RUNS[0].fetch_add(1, Ordering::Relaxed);
}

fn core1_alarm() {
    ALARM_RUNS[1].fetch_add(1, Ordering::Relaxed);
}

/// Core 1: install its own `msip` handler, then run its own comparator.
fn core1_main() -> ! {
    interrupt::set_machine_software_handler(core1_msip);
    interrupt::set_machine_software_level(InterruptLevel::LOW.number());
    interrupt::unmask_machine_software();

    // SAFETY: core 0 created the `Systimer` before starting this core, and this
    // comparator is not used by anybody else.
    let alarm = unsafe { Alarm1::steal() };
    alarm.claim_interrupt(CpuInterrupt::new(CORE1_ALARM_LINE), core1_alarm);
    alarm.set_period(Duration::from_micros(2_000));

    // SAFETY: both handlers are installed and their sources are wired up.
    unsafe { interrupt::enable() };

    // Poke itself and wait for the handler to take it before telling core 0 to
    // poke it as well: core 0's poke has to land as a second interrupt, which it
    // only does once this one has been handled.
    interrupt::raise_machine_software(CoreId::Core1.as_index() as u32);
    while MSIP_RUNS[1].load(Ordering::Relaxed) == 0 {
        core::hint::spin_loop();
    }
    CORE1_READY.store(true, Ordering::Release);

    loop {
        core::hint::spin_loop();
    }
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    let systimer = Systimer::init(dp.SYSTIMER);
    systimer.unit0.start();

    // Core 0's own sources.
    systimer
        .alarm0
        .claim_interrupt(CpuInterrupt::new(CORE0_ALARM_LINE), core0_alarm);
    systimer.alarm0.set_period(Duration::from_micros(1_000));

    interrupt::set_machine_software_handler(core0_msip);
    interrupt::set_machine_software_level(InterruptLevel::LOW.number());
    interrupt::unmask_machine_software();
    // SAFETY: the `msip` handler is installed and nothing else uses line ids 22
    // and 23 on this core.
    unsafe { interrupt::enable() };

    let mut mc = Multicore::init(dp.LP_SYS, dp.HP_SYS, dp.PMU, dp.HP_SYS_CLKRST);
    // SAFETY: `CORE1_STACK` is a static nothing else touches, and `core1_main`
    // never returns.
    unsafe { mc.launch_core1(core1_main, &CORE1_STACK) };

    // Poke itself once.
    interrupt::raise_machine_software(CoreId::Core0.as_index() as u32);

    // Wait until core 1 is listening, then poke it across the CLINT window.
    while !CORE1_READY.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }
    interrupt::raise_machine_software(CoreId::Core1.as_index() as u32);

    loop {
        // Ten millisecond ticks: `espflash` moves the serial control lines about
        // 100 ms before it resets the chip, and core 1 has to be back in reset
        // before that reset lands.
        for _ in 0..100 {
            delay::delay_ms(10);
            if mc.poll_reset_assist(&serial) {
                defmt::warn!("host asked for a reset; core 1 parked, reset can land");
                loop {
                    core::hint::spin_loop();
                }
            }
        }

        let msip0 = MSIP_RUNS[0].load(Ordering::Relaxed);
        let msip1 = MSIP_RUNS[1].load(Ordering::Relaxed);
        let alarm0 = ALARM_RUNS[0].swap(0, Ordering::Relaxed);
        let alarm1 = ALARM_RUNS[1].swap(0, Ordering::Relaxed);

        if msip0 == 1 && msip1 == 2 {
            defmt::info!("msip: ok (self {=u32}, self+cross {=u32})", msip0, msip1);
        } else {
            defmt::error!(
                "msip: FAIL (self {=u32}, expect 1; crossed {=u32}, expect 2)",
                msip0,
                msip1
            );
        }

        // 1 kHz on core 0 against 500 Hz on core 1: a 2:1 ratio within a few
        // percent, and both non-zero, which is what "each core has its own
        // comparator" has to look like.
        let ratio_ok = alarm0 > 0 && alarm1 > 0 && alarm0.abs_diff(alarm1 * 2) * 20 < alarm0;
        if ratio_ok {
            defmt::info!(
                "comparators: ok ({=u32} Hz on core 0, {=u32} Hz on core 1)",
                alarm0,
                alarm1
            );
        } else {
            defmt::error!(
                "comparators: FAIL ({=u32} and {=u32} per second)",
                alarm0,
                alarm1
            );
        }
    }
}
