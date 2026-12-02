//! A peripheral refusing a light-sleep request.
//!
//! `PMU_SLP_REJECT_EN` and `PMU_SLEEP_REJECT_ENA` let a wake-up source refuse
//! the request instead of letting the state machine cut a clock a peripheral is
//! still using: the wait ends at once, the wake-up mask comes back empty, and
//! `PMU_SLP_REJECT_CAUSE_REG` names the source. The driver carried that path
//! since the first light-sleep commit without ever exercising it, because
//! nothing on this board asserted a source at entry.
//!
//! `EXT_IO` makes that easy: it is a *level* comparator, and LP pad GPIO0 is
//! turned into an output at the low level, which is also the level armed as the
//! wake condition. The source is therefore already asserted when the request
//! goes out, and the same pad gives the A/B:
//!
//! 1. a plain timer sleep, timed with the LP timer — the one clock that keeps
//!    counting while the HP domain is gated. `delay::micros()` reads the HP
//!    machine timer, which stops with the CPU, so it cannot time a sleep;
//! 2. the pad at the wake level with no reject mask — the sleep ends at once
//!    with `EXT_IO` as the cause;
//! 3. the same request, with `EXT_IO` allowed to refuse it — empty mask,
//!    `reject_cause()` names `EXT_IO`, and the wait ends without a sleep;
//! 4. the pad at the other level — the reject mask is inert and a timer sleep
//!    runs to its end.
//!
//! ```text
//! cargo run --bin light_sleep_reject
//! -->
//! 1: timer sleep          : 100901 us
//! 2: pad low, no reject   : 402 us
//! 3: pad low, rejecting   : 409 us
//! 4: pad high, rejecting  : 100396 us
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
use esp32p4_hal::pac::{self, Peripherals};
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// The LP pad the `EXT_IO` comparator watches.
const PIN: u8 = 0;
/// How long the timer sleeps should last.
const SLEEP_US: u64 = 100_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(300);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    // SAFETY: fixed MMIO block; reads only.
    let regs = unsafe { &*pac::PMU::PTR };
    let dump = |serial: &mut UsbSerialJtag, name: &str, ticks: u64| {
        let _ = writeln!(
            serial,
            "   {name}: status0 {:#x}, reject {:#x}, int {:#x}, ticks {ticks}",
            regs.slp_wakeup_status0.read_bits(),
            regs.slp_wakeup_status1.read_bits() & pac::pmu::SlpWakeupStatus1::REJECT_CAUSE_MASK,
            pmu.last_sleep_interrupt()
        );
    };
    let elapsed = |ticks: u64| {
        (pmu.timer_ticks().wrapping_sub(ticks)) * 1_000_000 / u64::from(pmu.timer_hz())
    };

    dump(&mut serial, "boot", pmu.timer_ticks());

    // ── 1: a plain timer sleep ─────────────────────────────────────────────
    pmu.wakeup_timer(SLEEP_US);
    let t0 = pmu.timer_ticks();
    let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new());
    let _ = writeln!(serial, "1: timer sleep          : {} us", elapsed(t0));
    dump(&mut serial, "after 1", pmu.timer_ticks());
    assert!(
        cause.contains(Wakeup::TIMER0),
        "the timer was the wake source"
    );

    // ── 2: pad at the wake level, nothing allowed to refuse ────────────────
    lp_gpio::arm_wakeup_output(PIN);
    pmu.wakeup_pins(1 << PIN, 0);
    let t0 = pmu.timer_ticks();
    let cause = pmu.light_sleep(Wakeup::EXT_IO, LightSleep::new());
    let _ = writeln!(serial, "2: pad low, no reject   : {} us", elapsed(t0));
    dump(&mut serial, "after 2", pmu.timer_ticks());
    assert!(
        cause.contains(Wakeup::EXT_IO),
        "the pad was already at the wake level"
    );
    assert!(
        pmu.reject_cause().is_empty(),
        "nothing was allowed to refuse it"
    );

    // ── 3: the same request, with the source allowed to refuse it ──────────
    let t0 = pmu.timer_ticks();
    let cause = pmu.light_sleep(Wakeup::EXT_IO, LightSleep::new().rejecting(Wakeup::EXT_IO));
    let _ = writeln!(serial, "3: pad low, rejecting   : {} us", elapsed(t0));
    dump(&mut serial, "after 3", pmu.timer_ticks());
    assert!(
        cause.is_empty(),
        "a refused request must not report a wake-up source"
    );
    assert!(
        pmu.reject_cause().contains(Wakeup::EXT_IO),
        "the pad is what refused the request"
    );
    assert!(
        pmu.last_sleep_interrupt() & pac::pmu::IntRaw::SOC_SLEEP_REJECT_INT_RAW != 0,
        "the state machine reported a refusal"
    );

    // ── 4: pad at the other level, so the reject mask is inert ─────────────
    lp_gpio::drive(PIN, true);
    pmu.wakeup_timer(SLEEP_US);
    let t0 = pmu.timer_ticks();
    let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new().rejecting(Wakeup::EXT_IO));
    let _ = writeln!(serial, "4: pad high, rejecting  : {} us", elapsed(t0));
    dump(&mut serial, "after 4", pmu.timer_ticks());
    assert!(
        cause.contains(Wakeup::TIMER0),
        "the timer was the wake source"
    );
    assert!(
        pmu.reject_cause().is_empty(),
        "the pad was at the other level"
    );

    let _ = writeln!(serial, "done");
    loop {
        delay::delay_ms(1_000);
    }
}
