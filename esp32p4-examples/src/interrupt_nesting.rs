//! Levels, nesting and the threshold, checked against two comparators and `msip`.
//!
//! Five properties, all of them things the interrupt code claims:
//!
//! - **Preemption.** The `COMP1` handler runs at level 2 and is marked
//!   preemptible; `COMP2` is armed for 0.5 ms later at level 6, and the outer
//!   handler holds the CPU across that deadline. Level 6 must run *inside* level
//!   2.
//! - **Equal level.** The same pair with both at level 4 must not nest: the
//!   effective threshold is `max(TH, MIL)`, so a level equal to the running one
//!   waits.
//! - **Lower level.** Level 3 must wait for a level 6 handler for the same
//!   reason.
//! - **Threshold.** `msip` at level 2 stays pending while
//!   [`interrupt::set_threshold`] is at level 3 and is served once it drops back
//!   to level 0.
//! - **Order.** With level 4 and level 2 both pending behind a level 5
//!   threshold, dropping the threshold serves level 4 first.
//!
//! Each line prints `ok` or `FAIL`; the run ends with a summary and then idles.
//!
//! ```text
//! cargo run --bin interrupt_nesting
//! ```

#![no_std]
#![no_main]

// The default `defmt-usb` transport installs the USB Serial/JTAG logger; `main`
// opens its port first so log statements are not dropped.
// `--no-default-features --features defmt-rtt` selects RTT instead.
#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use esp32p4_hal::delay;
use esp32p4_hal::interrupt::{self, CpuInterrupt, Interrupt, Level};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::systimer::{Alarm1, Alarm2, Systimer, TICKS_PER_US, Unit0};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// CPU lines the two comparators are routed to.
const OUTER_LINE: CpuInterrupt = CpuInterrupt::new(21);
const INNER_LINE: CpuInterrupt = CpuInterrupt::new(22);

/// When the outer comparator fires, and when the inner one does. The gap is what
/// the outer handler's busy-wait spans.
const OUTER_DELAY_US: u64 = 2_000;
const INNER_DELAY_US: u64 = 2_500;
const HOLD_US: u32 = 2_000;

/// What the outer handler saw.
static OUTER_ENTERED: AtomicBool = AtomicBool::new(false);
static OUTER_SAW_INNER: AtomicBool = AtomicBool::new(false);
static OUTER_LEVEL: AtomicU32 = AtomicU32::new(u32::MAX);
static OUTER_IN_INTERRUPT: AtomicBool = AtomicBool::new(false);
static OUTER_DONE: AtomicBool = AtomicBool::new(false);

/// What the inner handler saw.
static INNER_RAN: AtomicBool = AtomicBool::new(false);
static INNER_LEVEL: AtomicU32 = AtomicU32::new(u32::MAX);
static INNER_IN_INTERRUPT: AtomicBool = AtomicBool::new(false);

/// `msip` handler runs.
static POKES: AtomicU32 = AtomicU32::new(0);

/// The first two handlers that ran, as marks: `i` for the inner comparator, `m`
/// for `msip`.
static ORDER: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static ORDER_LEN: AtomicU32 = AtomicU32::new(0);

/// Record that a handler ran, keeping the first two in order.
///
/// Atomics only: a handler may be nested by another one, and this must not be
/// able to block.
fn record(mark: u8) {
    let at = ORDER_LEN.fetch_add(1, Ordering::Relaxed) as usize;
    if at < ORDER.len() {
        ORDER[at].store(mark as u32, Ordering::Relaxed);
    }
}

/// The outer handler: reports its own view, then holds the CPU across the inner
/// comparator's deadline so that a higher level has a chance to preempt this.
fn outer_isr() {
    // SAFETY: `main` owns the `Systimer` and only ever arms this comparator; this
    // drops the request bit.
    unsafe { Alarm1::steal() }.clear();
    OUTER_LEVEL.store(interrupt::current_level() as u32, Ordering::Relaxed);
    OUTER_IN_INTERRUPT.store(interrupt::in_interrupt(), Ordering::Relaxed);
    OUTER_ENTERED.store(true, Ordering::Relaxed);

    delay::delay_us(HOLD_US);

    OUTER_SAW_INNER.store(INNER_RAN.load(Ordering::Relaxed), Ordering::Relaxed);
    OUTER_DONE.store(true, Ordering::Relaxed);
}

/// The inner handler: reports its own view and nothing else.
fn inner_isr() {
    // SAFETY: see `outer_isr`.
    unsafe { Alarm2::steal() }.clear();
    INNER_LEVEL.store(interrupt::current_level() as u32, Ordering::Relaxed);
    INNER_IN_INTERRUPT.store(interrupt::in_interrupt(), Ordering::Relaxed);
    INNER_RAN.store(true, Ordering::Relaxed);
    record(b'i');
}

/// `msip` handler: the dispatch cleared the pending bit, so counting is enough.
fn poke_isr() {
    POKES.fetch_add(1, Ordering::Relaxed);
    record(b'm');
}

#[cfg(feature = "defmt")]
fn report(label: &str, ok: bool) {
    // Spaced out: the USB-Serial-JTAG FIFO drops frames when several arrive in a
    // burst, and this way none of the results is lost.
    delay::delay_ms(100);
    if ok {
        defmt::info!("ok   {=str}", label);
    } else {
        defmt::error!("FAIL {=str}", label);
    }
}

#[cfg(not(feature = "defmt"))]
fn report(_label: &str, _ok: bool) {}

/// Busy-wait until `flag` is set, giving up after `us` microseconds.
fn wait_for(flag: &AtomicBool, us: u64) -> bool {
    let start = delay::micros();
    while !flag.load(Ordering::Relaxed) {
        if delay::micros() - start > us {
            return false;
        }
        core::hint::spin_loop();
    }
    true
}

/// Arm `COMP1` at `outer` level and `COMP2` at `inner` level, run one outer
/// interrupt, and say whether the inner one ran inside it.
fn probe(outer: Level, inner: Level) -> Option<bool> {
    interrupt::set_level(OUTER_LINE.number() as u32, outer.number());
    interrupt::set_level(INNER_LINE.number() as u32, inner.number());

    OUTER_ENTERED.store(false, Ordering::Relaxed);
    OUTER_SAW_INNER.store(false, Ordering::Relaxed);
    OUTER_LEVEL.store(u32::MAX, Ordering::Relaxed);
    OUTER_IN_INTERRUPT.store(false, Ordering::Relaxed);
    OUTER_DONE.store(false, Ordering::Relaxed);
    INNER_RAN.store(false, Ordering::Relaxed);
    INNER_LEVEL.store(u32::MAX, Ordering::Relaxed);
    INNER_IN_INTERRUPT.store(false, Ordering::Relaxed);

    // SAFETY: see `outer_isr`.
    let now = unsafe { Unit0::steal() }.ticks();
    unsafe { Alarm2::steal() }.set_target_ticks(now + INNER_DELAY_US * TICKS_PER_US);
    unsafe { Alarm1::steal() }.set_target_ticks(now + OUTER_DELAY_US * TICKS_PER_US);

    let ran = wait_for(&OUTER_DONE, 100_000);
    // The inner one may still be on its way when it did not nest; let it land so
    // a failure reads as "did not nest" rather than "never fired".
    let inner_ran = wait_for(&INNER_RAN, 100_000);

    #[cfg(feature = "defmt")]
    if !ran || !inner_ran {
        defmt::error!(
            "probe {} -> {}: outer ran {}, inner ran {}, alarm1 still pending {}",
            outer.number(),
            inner.number(),
            OUTER_ENTERED.load(Ordering::Relaxed),
            INNER_RAN.load(Ordering::Relaxed),
            unsafe { Alarm1::steal() }.pending()
        );
        return None;
    }

    Some(OUTER_SAW_INNER.load(Ordering::Relaxed))
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    let systimer = Systimer::init(dp.SYSTIMER);
    systimer.unit0.start();

    report(
        "threshold starts at level 0",
        interrupt::threshold() == Level::LOW,
    );
    #[cfg(feature = "defmt")]
    defmt::info!(
        "threshold register {}",
        if interrupt::threshold_supported() {
            "present"
        } else {
            "absent on this die"
        }
    );

    // COMP1 is the preemptible one; COMP2 only has to fire.
    let outer = unsafe {
        interrupt::claim(
            Interrupt::SYSTIMER_TARGET1,
            OUTER_LINE,
            Level::new(2),
            outer_isr,
        )
    };
    outer.enable_preemption();
    let inner = unsafe {
        interrupt::claim(
            Interrupt::SYSTIMER_TARGET2,
            INNER_LINE,
            Level::new(6),
            inner_isr,
        )
    };
    // The comparators are taken here rather than through `claim_interrupt`,
    // which is what lets the outer one opt into preemption. That leaves the
    // comparator interrupt bits to unmask by hand.
    // SAFETY: `systimer` owns both comparators and nothing else touches them.
    unsafe { Alarm1::steal() }.unmask_interrupt();
    unsafe { Alarm2::steal() }.unmask_interrupt();

    interrupt::set_machine_software_handler(poke_isr);
    interrupt::set_machine_software_level(Level::new(2).number());
    interrupt::unmask_machine_software();

    outer.enable();
    inner.enable();
    // SAFETY: both handlers are installed, their sources are wired up and the
    // comparator requests were just cleared.
    unsafe { interrupt::enable() };

    // 1. A higher level nests into a preemptible handler.
    let nested = probe(Level::new(2), Level::new(6));
    report(
        "level 6 preempts a level 2 handler",
        nested == Some(true)
            && OUTER_LEVEL.load(Ordering::Relaxed) == 2
            && OUTER_IN_INTERRUPT.load(Ordering::Relaxed)
            && INNER_LEVEL.load(Ordering::Relaxed) == 6
            && INNER_IN_INTERRUPT.load(Ordering::Relaxed),
    );

    // 2. An equal level waits.
    report(
        "level 4 waits for a level 4 handler",
        probe(Level::new(4), Level::new(4)) == Some(false),
    );

    // 3. So does a lower one.
    report(
        "level 3 waits for a level 6 handler",
        probe(Level::new(6), Level::new(3)) == Some(false),
    );

    // 4. The threshold holds off everything at its level and below.
    POKES.store(0, Ordering::Relaxed);
    interrupt::set_threshold(Level::new(3));
    interrupt::raise_machine_software(interrupt::hart());
    delay::delay_us(500);
    let held = POKES.load(Ordering::Relaxed) == 0;
    interrupt::set_threshold(Level::LOW);
    delay::delay_us(500);
    let released = POKES.load(Ordering::Relaxed) > 0;
    report(
        "level 3 holds a level 2 poke, level 0 serves it",
        held && released,
    );

    // 5. Of two pending interrupts, the higher level goes first.
    POKES.store(0, Ordering::Relaxed);
    ORDER_LEN.store(0, Ordering::Relaxed);
    INNER_RAN.store(false, Ordering::Relaxed);
    interrupt::set_level(INNER_LINE.number() as u32, Level::new(4).number());
    interrupt::set_threshold(Level::new(5));
    let now = systimer.unit0.ticks();
    interrupt::raise_machine_software(interrupt::hart());
    // SAFETY: see `outer_isr`.
    unsafe { Alarm2::steal() }.set_target_ticks(now + 100 * TICKS_PER_US);
    delay::delay_us(500);
    let both_held = POKES.load(Ordering::Relaxed) == 0 && !INNER_RAN.load(Ordering::Relaxed);
    interrupt::set_threshold(Level::LOW);
    delay::delay_us(500);

    let first = ORDER[0].load(Ordering::Relaxed) as u8;
    let second = ORDER[1].load(Ordering::Relaxed) as u8;
    report(
        "level 4 runs before a pending level 2",
        both_held && first == b'i' && second == b'm',
    );

    #[cfg(feature = "defmt")]
    defmt::info!("done; threshold level {}", interrupt::threshold().number());

    let mut beat = 0u32;
    loop {
        delay::delay_ms(1_000);
        beat += 1;
        #[cfg(feature = "defmt")]
        defmt::info!("alive {}", beat);
    }
}
