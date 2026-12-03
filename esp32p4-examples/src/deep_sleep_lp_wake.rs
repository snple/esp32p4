//! Deep sleep woken by the LP core.
//!
//! The HP core arms nothing but `Wakeup::LP_CORE_WAKEUP`, starts an LP image and
//! sends the chip down. There is no timer and no pin in the mask: the only thing
//! that can bring the chip back is the LP core writing
//! `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP`, which is the LP-side half of the same
//! wake source (`esp32p4_lp::lp::pmu::trigger_hp`).
//!
//! The RTC watchdog is armed as the escape hatch: a poke that never happens ends
//! in a reset that says so, instead of a chip that never comes back.
//!
//! ```text
//! cargo run --bin deep_sleep_lp_wake
//! ```
//!
//! ```text
//! reset Some(CoreUsbUart), wake cause 0x2, PMU state 0x8101001
//! the LP core poked the HP domain awake after 68000 ticks, hand-shake 0x0
//! alive 1, LP heartbeat 10144428
//! ```
//!
//! Two things decide whether the poke arrives, both of them learnt on the board:
//!
//! - **The request clears the wake-up status.** A poke that lands before
//!   `Pmu::deep_sleep` raises the request is wiped by `arm`, so the image waits
//!   for the HP core to release it (`arg0`) immediately before the request.
//! - **The LP timer keeps counting without the LP peripherals.** The image times
//!   its delay on `LP_TIMER`, and that counter keeps running across a sleep that
//!   cuts the LP peripheral domain, so no domain has to be kept powered for it.
//!   The measured 68000 ticks are the 500 ms of this example at 136 kHz.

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
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_WAKE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_wake_hp.elf"));

/// How long the LP core waits before it pokes the HP side.
const WAKE_DELAY_MS: u32 = 500;
/// How long the RTC watchdog waits before it gives up on the poke, in seconds.
const WATCHDOG_SECONDS: u32 = 10;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    // The host takes a moment to open the port after the chip restarts, and
    // anything printed after the sleep request is gone with the domain: the
    // report below is only readable if the host is already reading and the FIFO
    // has been emptied before the request goes out.
    delay::delay_ms(1_500);

    // LP SRAM keeps the record across the sleep and the reset that ends it, but
    // its clock gate and reset line come out closed: reading it first stalls the
    // bus with nothing to show for it.
    open_lp_sram(&dp.LP_AON_CLKRST);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);

    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };

    disarm_rtc_watchdog();

    // `LP_STORE8[0]` is the bit `Pmu::deep_sleep` sets — and that the ROM reads —
    // to ask for the deep-sleep wake path. The wake status keeps whatever the
    // last light sleep returned, so this bit is what makes it trustworthy.
    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };
    let woke = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);

    // A wake never comes back to the call that slept, so this path reports and
    // parks instead of sleeping again; `-> !` is also what lets the branch below
    // keep the peripheral handles for the run that goes down.
    //
    // A watchdog reset of the whole chip clears the always-on domain, so it
    // takes the deep-sleep marker with it: the reset reason is what is left to
    // recognise the escape hatch by.
    let reset = reset_reason(Cpu::ProCpu);
    if woke || reset == Some(ResetReason::SysRwdg) {
        report_wake(dp.PMU, dp.LP_TIMER, &clocks, &shared, &mut serial);
    }

    // What the image left behind last time. A watchdog reset clears the LP
    // domain's state but not the image's own record, so this is how a run that
    // never woke can be told from one that was cut short.
    let _ = writeln!(
        serial,
        "previous LP record: started {}, waited {} ticks, poke {:#x}, heartbeat {}",
        shared.slot(0),
        shared.slot(2),
        shared.slot(3),
        shared.heartbeat()
    );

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

    arm_rtc_watchdog(pmu.slow_hz().saturating_mul(WATCHDOG_SECONDS));
    let _ = writeln!(
        serial,
        "deep sleeping with only {:#x} armed; the LP core pokes it awake in {WAKE_DELAY_MS} ms",
        Wakeup::LP_CORE_WAKEUP.bits()
    );
    // The console drops whatever it has not handed over when the domain goes
    // down, so the last line has to be given time to leave the FIFO.
    delay::delay_ms(300);
    // Released only now: the image waits for this word, then for its delay, and
    // the request below clears the wake-up status, so a poke that came earlier
    // would be thrown away.
    shared.set_arg0(pmu.slow_hz() / 1_000 * WAKE_DELAY_MS);
    pmu.deep_sleep(
        Wakeup::LP_CORE_WAKEUP,
        DeepSleep::new().keep_watchdog_running(),
    );
}

/// Reports what woke the chip and parks: the HP domain was restarted, so there
/// is nothing to return to.
fn report_wake(
    pmu_block: esp32p4_hal::pac::PMU,
    timer: esp32p4_hal::pac::LP_TIMER,
    clocks: &ClockTree,
    shared: &LpShared,
    serial: &mut UsbSerialJtag,
) -> ! {
    // Nothing must be read out of the PSRAM before the driver has restored its
    // supply, which is why the report happens after `Pmu::init`.
    let pmu = Pmu::init(pmu_block, timer, clocks);
    delay::delay_ms(1_500);

    let cause = pmu.wake_cause();
    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {:#x}, PMU state {:#x}",
        reset_reason(Cpu::ProCpu),
        cause.bits(),
        pmu.main_state()
    );

    // The escape hatch fired: the LP core never poked the HP domain. The image's
    // own record says how far it got.
    if reset_reason(Cpu::ProCpu) == Some(ResetReason::SysRwdg) {
        let _ = writeln!(
            serial,
            "the watchdog ended the sleep: the LP core waited {} ticks and its poke {:#x} \
             (heartbeat {})",
            shared.slot(2),
            shared.slot(3),
            shared.heartbeat()
        );
        park();
    }

    if !cause.contains(Wakeup::LP_CORE_WAKEUP) {
        let _ = writeln!(serial, "woken by something other than the LP core");
        park();
    }

    let _ = writeln!(
        serial,
        "the LP core poked the HP domain awake after {} ticks, hand-shake {:#x}",
        shared.slot(2),
        shared.slot(3)
    );
    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        let _ = writeln!(serial, "alive {beat}, LP heartbeat {}", shared.heartbeat());
        delay::delay_ms(1_000);
    }
}

/// Waits forever, leaving the console attached.
fn park() -> ! {
    loop {
        delay::delay_ms(1_000);
    }
}

/// Opens the LP SRAM clock gate and releases its reset, so the record the LP
/// image left behind can be read.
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
        // Stage 0 resets the whole system: `3` in this encoding (`4` is
        // `RESET_RTC`, which leaves the HP core where it is). `PAUSE_IN_SLP`
        // (bit 9) stays clear so the counter keeps going through the sleep.
        wdt.config0
            .write_bits((1 << 31) | (3 << 28) | (3 << 13) | (1 << 11) | (1 << 10));
        // The hold value counts at 1/2^(1 + `EFUSE_WDT_DELAY_SEL`) of the slow clock
        // (TRM: `startup_timeout = value * 2^(sel+1)`; this die has sel = 0).
        wdt.config1.write_bits(ticks >> 1);
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
        wdt.feed.write_bits(esp32p4_hal::pac::lp_wdt::Feed::FEED);
    }
}
