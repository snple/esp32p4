//! RTC timer: the 48-bit count, both comparators and the log.
//!
//! Every check is against the crystal, which is the only other clock the board
//! has that is accurate enough to grade a 136 kHz RC oscillator: the machine
//! timer counts CPU cycles, so it is the reference here, and
//! [`ClockTree::calibrate_lp_slow`] uses the same crystal.
//!
//! | Check | Covers |
//! |-------|--------|
//! | 100 ms of `ticks()` against the machine timer | the count and its conversion |
//! | 1000 consecutive reads | monotonicity |
//! | `arm_after` on comparator 0 and 1, polled | both targets, both orderings of the code path |
//! | the two comparators armed at once | they are independent |
//! | two `trigger_log` calls | `BUF0`/`BUF1` keep the last two triggers |
//! | `disarm` | disarming drops the flag |
//!
//! The comparators are polled, not driven by an interrupt: on this board a
//! comparator's interrupt stops the core inside the trap entry (the same happens
//! with `systimer`'s alarms), so the interrupt path of this driver is unverified.
//! See [`docs/boot.md`](../docs/boot.md) for what was ruled out.
//!
//! ```text
//! cargo run --release --bin rtc_timer
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::clock::{ClockTree, LpSlowSource};
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::rtc_timer::RtcTimer;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    // The RTC timer takes the clock controller by reference; the clock tree takes
    // it by value, so the timer goes first.
    let rtc = RtcTimer::init(dp.LP_TIMER, &dp.LP_AON_CLKRST);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let _machine_timer = MachineTimer::init(clocks.cpu_hz());

    // 0. The external 32.768 kHz crystal, if this board carries one. No register
    //    says whether it is there, so the source is switched and the rate
    //    measured - a board without a crystal counts zero ticks and is switched
    //    back. This runs before the calibration because `TIMG0` can only be given
    //    to `calibrate_lp_slow` once.
    clocks.enable_lp_slow_xtal32k(&dp.PMU);
    clocks.set_lp_slow_source(LpSlowSource::Xtal32k);
    let switched = rtc.ticks();
    delay::delay_ms(100);
    let xtal_ticks = rtc.ticks() - switched;
    clocks.set_lp_slow_source(LpSlowSource::RcSlow);
    clocks.disable_lp_slow_xtal32k(&dp.PMU);
    let _ = writeln!(
        serial,
        "xtal32k    {} ticks in 100 ms ({} Hz) - {}",
        xtal_ticks,
        xtal_ticks * 10,
        if (3_200..=3_350).contains(&xtal_ticks) {
            "present\r\n"
        } else {
            "no crystal on this board\r\n"
        }
    );

    // `RC_SLOW` runs about 16% below its nameplate; calibrating against the
    // crystal is what makes the conversion below mean anything.
    clocks.calibrate_lp_slow(dp.TIMG0);
    let nominal = clocks.lp_slow_hz();
    let hz = clocks.lp_slow_timer_hz();

    let _ = writeln!(
        serial,
        "\r\nRTC timer, LP_SLOW_CLK {} Hz nominal, {} Hz measured, CPU {} MHz\r\n",
        nominal,
        hz,
        clocks.cpu_hz() / 1_000_000
    );

    // 1. The count against the machine timer.
    let start_us = delay::micros();
    let t0 = rtc.ticks();
    delay::delay_ms(100);
    let t1 = rtc.ticks();
    let wall_us = delay::micros() - start_us;
    let rtc_us = RtcTimer::ticks_to_micros(t1 - t0, hz);
    let error = (rtc_us as i64 - wall_us as i64) * 100 / wall_us as i64;
    let _ = writeln!(
        serial,
        "count      {} ticks = {} us, wall {} us ({}%), +{} ticks\r\n",
        t1,
        rtc_us,
        wall_us,
        error,
        t1 - t0
    );

    // 2. Monotonicity: the counter never goes back.
    let mut previous = rtc.ticks();
    let mut monotonic = true;
    let mono_start = delay::micros();
    for _ in 0..100 {
        let now = rtc.ticks();
        monotonic &= now >= previous;
        previous = now;
    }
    let _ = writeln!(
        serial,
        "monotonic  {} of 100 reads, {} us each\r\n",
        monotonic,
        (delay::micros() - mono_start) / 100
    );

    // 3. Each comparator on its own, polled. They are distinct types, the way
    //    `systimer`'s alarms are, so each gets its own few lines.
    let start = rtc.ticks();
    rtc.alarm0.arm_after(RtcTimer::micros_to_ticks(250_000, hz));
    while !rtc.alarm0.pending() {
        core::hint::spin_loop();
    }
    let cmp0_us = RtcTimer::ticks_to_micros(rtc.ticks() - start, hz);
    rtc.alarm0.clear();

    let start = rtc.ticks();
    rtc.alarm1.arm_after(RtcTimer::micros_to_ticks(250_000, hz));
    while !rtc.alarm1.pending() {
        core::hint::spin_loop();
    }
    let cmp1_us = RtcTimer::ticks_to_micros(rtc.ticks() - start, hz);
    rtc.alarm1.clear();

    let _ = writeln!(
        serial,
        "poll 250   cmp0 {} us, cmp1 {} us\r\n",
        cmp0_us, cmp1_us
    );

    // 4. Both at once, in the opposite order: they are separate comparators, and
    //    the later deadline has the earlier comparator number here.
    let start = rtc.ticks();
    rtc.alarm1.arm_after(RtcTimer::micros_to_ticks(150_000, hz));
    rtc.alarm0.arm_after(RtcTimer::micros_to_ticks(450_000, hz));
    let mut cmp1_at = None;
    let mut cmp0_at = None;
    while cmp0_at.is_none() {
        let now = rtc.ticks();
        if cmp1_at.is_none() && rtc.alarm1.pending() {
            cmp1_at = Some(now - start);
        }
        if rtc.alarm0.pending() {
            cmp0_at = Some(now - start);
        }
    }
    let _ = writeln!(
        serial,
        "two at once cmp1 fired at {} us, cmp0 at {} us\r\n",
        RtcTimer::ticks_to_micros(cmp1_at.unwrap_or(0), hz),
        RtcTimer::ticks_to_micros(cmp0_at.unwrap_or(0), hz)
    );
    rtc.alarm0.disarm();
    rtc.alarm1.disarm();

    // 6. The timestamp log keeps the last two triggers.
    rtc.trigger_log();
    let (first, _) = rtc.logged();
    delay::delay_ms(10);
    rtc.trigger_log();
    let (second, previous) = rtc.logged();
    let _ = writeln!(
        serial,
        "log        first {} second {} (moved? {}), {} ticks apart\r\n",
        first,
        second,
        previous == first,
        second - first
    );

    // 7. Disarming drops the flag, so a cancelled alarm cannot look fired.
    rtc.alarm0.arm_after(RtcTimer::micros_to_ticks(1_000, hz));
    delay::delay_ms(10);
    let pending_before = rtc.alarm0.pending();
    rtc.alarm0.disarm();
    let _ = writeln!(
        serial,
        "disarm     pending before {} after {}\r\n",
        pending_before,
        rtc.alarm0.pending()
    );

    let _ = writeln!(serial, "overflow   {}\r\n", rtc.overflowed());

    // Keep the count visible: it is the one time base that also runs while the
    // chip sleeps, so a program that wants a monotonic second can just read it.
    loop {
        delay::delay_ms(1_000);
        let _ = writeln!(
            serial,
            "uptime     {} us\r\n",
            RtcTimer::ticks_to_micros(rtc.ticks(), hz)
        );
    }
}
