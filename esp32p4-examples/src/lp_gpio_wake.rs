//! Deep sleep ended by the LP GPIO block's own edge detector.
//!
//! This is the other pad wake the reference manual describes (chapter 11,
//! "LP GPIO 唤醒"): each LP pad has a `WAKEUP_ENABLE` and an `INT_TYPE` in the
//! always-on LP GPIO block, the detector accepts edges as well as levels, and it
//! works from a deep sleep **as long as the LP peripheral domain is powered**.
//! The one non-obvious requirement is that domain: a plain deep sleep cuts it,
//! and the detector goes with it, which is why the sleep below keeps it
//! ([`DeepSleep::with_lp_peripherals`]).
//!
//! The pad is GPIO8, an LP output the image drives high half a second into the
//! sleep. The condition is a rising edge, so the level the pad starts at does
//! not matter — only the transition does.
//!
//! An RTC-timer wake is armed at the same time, so a detector that never fires
//! ends in a report instead of a board that never comes back.
//!
//! ```text
//! cargo run --release --bin lp_gpio_wake
//! -->
//! deep sleeping on a rising edge of pad 8; the LP core drives it in 500 ms
//! reset Some(CorePmuPowerDown), wake cause 0x200, lp pads woken 0x100 — the edge woke it
//! LP_SLEEP digital power 0x0 (the LP peripherals were kept)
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
use esp32p4_hal::gpio::InterruptType;
use esp32p4_hal::lp_gpio;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{DeepSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_WAKE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_pin_wake.elf"));

/// The pad the LP core drives, and the one the LP GPIO detector watches.
const PIN: u8 = 8;
/// How long the LP core waits before it moves the pad.
const WAKE_DELAY_MS: u32 = 500;
/// Escape hatch: how long the timer is given before it ends the sleep itself.
const FALLBACK_SECONDS: u32 = 5;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    open_lp_sram(&dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    disarm_rtc_watchdog();

    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };
    let woke = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);
    if woke {
        report_wake(&shared, &mut serial);
    }

    // The pad the detector watches: an LP output, starting low so the rising
    // edge is the image's doing.
    lp_gpio::arm_wakeup_output(PIN);

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        clocks.lp(),
        Config {
            clock: LpClockSource::RcFast,
            ..Config::default()
        },
    );
    if let Err(error) = lp.load_elf(LP_WAKE) {
        let _ = writeln!(serial, "lp: load failed: {error:?}");
        park();
    }
    if let Err(error) = lp.start() {
        let _ = writeln!(serial, "lp: start failed: {error:?}");
        park();
    }
    let (_, _, pmu_regs) = lp.release();
    let pmu = Pmu::init(pmu_regs, dp.LP_TIMER, &clocks);

    pmu.wakeup_lp_gpio(1 << PIN, InterruptType::PositiveEdge);
    pmu.wakeup_timer(u64::from(FALLBACK_SECONDS) * 1_000_000);
    let _ = writeln!(
        serial,
        "deep sleeping on a rising edge of pad {PIN}; the LP core drives it in {WAKE_DELAY_MS} ms"
    );
    delay::delay_ms(300);
    shared.set_arg0(pmu.timer_hz() / 1_000 * WAKE_DELAY_MS);
    shared.set_arg1(1 << PIN);
    pmu.deep_sleep(
        Wakeup::LP_GPIO | Wakeup::TIMER0,
        DeepSleep::new().with_lp_peripherals(),
    );
}

fn report_wake(shared: &LpShared, serial: &mut UsbSerialJtag) {
    let pmu = unsafe { &*esp32p4_hal::pac::PMU::PTR };
    let cause = pmu.slp_wakeup_status0.read_bits()
        & esp32p4_hal::pac::pmu::SlpWakeupStatus0::WAKEUP_CAUSE_MASK;
    let pads = lp_gpio::wakeup_status();
    let by_edge = cause & Wakeup::LP_GPIO.bits() != 0 && pads == 1 << PIN;
    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {cause:#x}, lp pads woken {pads:#x} — {}",
        reset_reason(Cpu::ProCpu),
        if by_edge {
            "the edge woke it"
        } else {
            "FAIL: the timer ended it"
        }
    );
    // `LP_SLEEP`'s digital-power word, read back in the next boot: zero means the
    // LP peripheral domain — the detector's supply — was left on.
    let _ = writeln!(
        serial,
        "LP_SLEEP digital power {:#x}, the LP core drove pad {PIN} high after {} ticks",
        pmu.lp_sleep_lp_dig_power.read_bits(),
        shared.slot(2)
    );
}

fn park() -> ! {
    loop {
        delay::delay_ms(1_000);
    }
}

fn open_lp_sram(clkrst: &esp32p4_hal::pac::LP_AON_CLKRST) {
    clkrst
        .lp_aonclkrst_lp_clk_en
        .set_lp_aonclkrst_ck_en_lp_ram();
    clkrst
        .lp_aonclkrst_lpmem_force
        .set_lp_aonclkrst_lpmem_clk_force_on();
    clkrst
        .lp_aonclkrst_lp_rst_en
        .clr_lp_aonclkrst_rst_en_lp_ram();
}

fn disarm_rtc_watchdog() {
    use esp32p4_hal::pac::LP_WDT;

    unsafe {
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.config0.modify_bits(|v| v & !(1 << 31));
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
    }
}
