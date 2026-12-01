//! Light sleep on the HP core.
//!
//! The example measures what can be measured and then makes one attempt at the
//! sleep itself:
//!
//! 1. The RTC timer counts at the LP slow clock, and its comparator 0 fires
//!    when armed.
//! 2. A sleep request with the timer as the wake-up source.
//! 3. What the PMU reports afterwards: the cause, and the state its machine is
//!    in.
//!
//! Everything is printed as text, because the USB Serial/JTAG port of this board
//! re-enumerates and a lost chunk of text is readable while a lost chunk of
//! `defmt` frames is not.
//!
//! # Status
//!
//! The sleep entry does not wake this board (ESP32-P4 v3.2) yet — see the note
//! at the top of [`esp32p4_hal::pmu`]. The watchdog below is what keeps the
//! example from leaving the chip stopped: it resets it three seconds after a
//! request that never comes back, and the next boot prints how far the previous
//! run got, because the console does not survive the sleep either.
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
use esp32p4_pac::lp_wdt::{Config0, Date, Feed};
use esp32p4_pac::{LP_AON_CLKRST, LP_WDT};

/// How long the timed sleep should last.
const SLEEP_US: u64 = 100_000;

/// LP SRAM word that records how far a run got, and the two values it can hold.
const BREADCRUMB: usize = 0x5010_FFC0;
const MARK_SLEEPING: u32 = 0x5ee9_0001;
const MARK_WOKEN: u32 = 0x08a4_0002;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let pmu = Pmu::new(dp.PMU, dp.LP_TIMER, clocks.lp_slow_hz());

    let _ = writeln!(
        serial,
        "LP_SLOW_CLK {} Hz, LP_FAST_CLK {:?} {} Hz, PMU state {:#x}",
        pmu.slow_hz(),
        clocks.lp_fast_source(),
        clocks.lp_fast_hz(),
        pmu.main_state()
    );
    let _ = writeln!(
        serial,
        "previous run: {:#x} ({})",
        breadcrumb(),
        match breadcrumb() {
            MARK_SLEEPING => "asked for the sleep and never came back",
            MARK_WOKEN => "came back from the sleep",
            _ => "did not reach the sleep",
        }
    );
    let _ = writeln!(
        serial,
        "reset reason {:?}, wake cause {:#x}",
        reset_reason(Cpu::ProCpu),
        pmu.wake_cause().bits()
    );
    clear_breadcrumb();

    // A sleep request that never comes back leaves the chip stopped until the
    // power is cycled; the RTC watchdog turns that into a reset instead.
    arm_rescue_watchdog(3 * clocks.lp_slow_hz());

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
    breadcrumb_write(MARK_SLEEPING);
    let _ = writeln!(
        serial,
        "sleeping {SLEEP_US} us from state {:#x}, armed {:#x}",
        pmu.main_state(),
        Wakeup::TIMER0.bits()
    );

    let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new().keep_watchdog_running());
    breadcrumb_write(MARK_WOKEN);
    let _ = writeln!(
        serial,
        "woke with cause {:#x}, state {:#x}",
        cause.bits(),
        pmu.main_state()
    );

    let _ = writeln!(serial, "done");
    loop {
        feed_rescue_watchdog();
        delay::delay_ms(1_000);
    }
}

/// Arms the RTC watchdog as a `ticks`-tick system reset.
///
/// Nothing in the HAL drives the RTC watchdog yet; these are the registers it
/// takes, with the unlock key the vendor manual asks for.
fn arm_rescue_watchdog(ticks: u32) {
    lp_reset(1 << 26); // `RST_EN_LP_WDT`
    let wdt = unsafe { &*LP_WDT::PTR };
    wdt.date.modify_bits(|v| v | Date::CLK_EN);
    wdt.wprotect.write_bits(0x50d8_3aa1);
    // Stage 0 resets the system; the later stages stay off.
    wdt.config0
        .write_bits(Config0::WDT_EN | (3 << Config0::WDT_STG0_OFFSET));
    wdt.config1.write_bits(ticks);
    wdt.wprotect.write_bits(0);
    wdt.feed.write_bits(Feed::FEED);
}

/// Reloads the rescue watchdog.
fn feed_rescue_watchdog() {
    unsafe { &*LP_WDT::PTR }.feed.write_bits(Feed::FEED);
}

/// Pulses one of the LP peripheral reset lines.
fn lp_reset(bit: u32) {
    let rst = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_lp_rst_en;
    rst.modify_bits(|v| v | bit);
    rst.modify_bits(|v| v & !bit);
}

/// LP SRAM stays powered through a sleep and a reset of the HP domain, so it is
/// the only record of how far a run that never printed got.
fn breadcrumb_write(mark: u32) {
    lp_sram_powered();
    // SAFETY: the last word of LP SRAM, which nothing else uses.
    unsafe { core::ptr::write_volatile(BREADCRUMB as *mut u32, mark) }
}

fn breadcrumb() -> u32 {
    lp_sram_powered();
    // SAFETY: see `breadcrumb_write`.
    unsafe { core::ptr::read_volatile(BREADCRUMB as *const u32) }
}

fn clear_breadcrumb() {
    breadcrumb_write(0);
}

/// Clocks LP SRAM and releases it from reset, the way `LpCore::init` does.
fn lp_sram_powered() {
    let aon = unsafe { &*LP_AON_CLKRST::PTR };
    aon.lp_aonclkrst_lp_clk_en.set_lp_aonclkrst_ck_en_lp_ram();
    aon.lp_aonclkrst_lpmem_force
        .set_lp_aonclkrst_lpmem_clk_force_on();
    aon.lp_aonclkrst_lp_rst_en.clr_lp_aonclkrst_rst_en_lp_ram();
}
