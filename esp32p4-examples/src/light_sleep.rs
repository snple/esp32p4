//! Light sleep on the HP core.
//!
//! Three things, in order:
//!
//! 1. the `RTC_TIMER` counts at the LP slow clock, and its comparator 0 fires
//!    when armed — the timer is the wake-up source used below;
//! 2. one timed sleep;
//! 3. the wake-up cause, and a heartbeat afterwards.
//!
//! It also prints the `PMU_HP_ACTIVE` registers before and after the driver
//! touches them, because they are the configuration the state machine applies
//! again when it comes back — that is where the sleep currently fails.
//!
//! # Status
//!
//! The sleep does not come back on the ESP32-P4 v3.2 board yet: it prints
//! `sleeping ...` and stops. The pads stay in their sleep configuration across
//! that, so the USB console does not come back either, and neither does a
//! restart bring it back: **power-cycle the board afterwards**. See the status
//! section of [`esp32p4_hal::pmu`] for what was measured and what is left.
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
    for _ in 0..20_000_000u32 {
        core::hint::spin_loop();
    }

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);

    let _ = writeln!(serial, "\nHP_ACTIVE before: {}", active_state());
    let pmu = Pmu::new(dp.PMU, dp.LP_TIMER, &clocks);
    let _ = writeln!(serial, "HP_ACTIVE after:  {}", active_state());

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
        "reset reason {:?}, wake cause {:#x}",
        reset_reason(Cpu::ProCpu),
        pmu.wake_cause().bits()
    );

    // A sleep that never comes back leaves the chip stopped; the RTC watchdog
    // turns that into a restart instead.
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
    let _ = writeln!(
        serial,
        "sleeping {SLEEP_US} us from state {:#x}, armed {:#x}",
        pmu.main_state(),
        Wakeup::TIMER0.bits()
    );

    // The crystal stays up, which trades power for a shorter wake; the PLLs go
    // down with the HP domain and the driver brings back the two the rest of the
    // chip needs. The watchdog keeps counting, so a sleep that never returns
    // ends in a restart rather than a stopped chip.
    let cause = pmu.light_sleep(
        Wakeup::TIMER0,
        LightSleep::new().keep_xtal().keep_watchdog_running(),
    );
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

/// The `PMU_HP_ACTIVE` registers that decide whether a wake has a clock at all.
fn active_state() -> ActiveState {
    // SAFETY: a read of PMU registers nothing else is writing right now.
    let regs = unsafe { &*esp32p4_pac::PMU::PTR };
    ActiveState {
        sysclk: regs.hp_active_sysclk.read_bits(),
        ck_power: regs.hp_active_hp_ck_power.read_bits(),
        icg_func: regs.hp_active_icg_hp_func.read_bits(),
        bias: regs.hp_active_bias.read_bits(),
        regulator0: regs.hp_active_hp_regulator0.read_bits(),
    }
}

struct ActiveState {
    sysclk: u32,
    ck_power: u32,
    icg_func: u32,
    bias: u32,
    regulator0: u32,
}

impl core::fmt::Display for ActiveState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "sysclk {:#010x} ck_power {:#010x} icg_func {:#010x} \
             bias {:#010x} regulator0 {:#010x}",
            self.sysclk, self.ck_power, self.icg_func, self.bias, self.regulator0
        )
    }
}

/// Arms the RTC watchdog as a `ticks`-tick system reset.
///
/// Nothing in the HAL drives the RTC watchdog yet; these are the registers it
/// takes, with the unlock key the vendor manual asks for.
fn arm_rescue_watchdog(ticks: u32) {
    // `RST_EN_LP_WDT` has to be pulsed before the watchdog takes any register
    // write: until then it is held in reset and silently drops them.
    let rst = &unsafe { &*esp32p4_pac::LP_AON_CLKRST::PTR }.lp_aonclkrst_lp_rst_en;
    rst.modify_bits(|v| v | (1 << 26));
    rst.modify_bits(|v| v & !(1 << 26));

    let wdt = &unsafe { &*esp32p4_pac::LP_WDT::PTR };
    wdt.date
        .modify_bits(|v| v | esp32p4_pac::lp_wdt::Date::CLK_EN);
    wdt.wprotect.write_bits(0x50d8_3aa1);
    // Stage 0 resets the system; the later stages stay off.
    wdt.config0.write_bits(
        esp32p4_pac::lp_wdt::Config0::WDT_EN | (3 << esp32p4_pac::lp_wdt::Config0::WDT_STG0_OFFSET),
    );
    wdt.config1.write_bits(ticks);
    wdt.wprotect.write_bits(0);
    wdt.feed.write_bits(esp32p4_pac::lp_wdt::Feed::FEED);
}
