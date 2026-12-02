//! Deep sleep with a PMU post-mortem, optionally with an LP-core observer.
//!
//! The HP core cannot see `LP_SLEEP → LP_ACTIVE` itself: the domain that would
//! report it is the one that is off. The LP core can, because it is the one part
//! of the chip that can keep running while the HP domain is gone, and the PMU it
//! reads sits in the same low-power block — so when the state machine stops
//! moving, the watcher copies the whole PMU register block into LP SRAM and this
//! example prints it on the next run.
//!
//! [`LP_MODE`] picks what the LP core does: `None` leaves it in reset, exactly
//! as in [`deep_sleep`]; `Stopped` puts it into its sleep state first, which is
//! what the PMU expects before it takes the LP domain down; `Running` leaves it
//! looping so it can trace the sleep as it happens.
//!
//! [`KEEP_HP_DOMAINS`] picks the sleep itself. `true` only gates clocks, so the
//! report shows a clean round trip with the domains still powered. `false` asks
//! the PMU to power the HP domains down — a real deep sleep — and the watcher's
//! dump then shows the state machine's own state at the moment it switched.
//!
//! ```text
//! cargo run --bin deep_sleep_lp
//! ```
//!
//! The RTC watchdog is armed for five seconds and left unpaused, so a run that
//! never wakes ends in a reset with the record intact rather than in a stopped
//! chip. A reset of that kind also clears the PMU itself, which is why the
//! record has to live in LP SRAM.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::{Arguments, Write};

use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::main;
use esp32p4_hal::pac::{PMU, Peripherals};
use esp32p4_hal::pmu::{DeepSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, reset_reason_code};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_MAGIC, LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpCore};

/// How long the chip should stay down.
const SLEEP_US: u64 = 2_000_000;

/// `ResetReason::SysRwdg`: the RTC watchdog reset the whole chip.
const RESET_SYS_RWDG: u32 = 0x10;

/// What to do with the LP core before sleeping.
#[derive(Clone, Copy, PartialEq, Debug)]
enum LpMode {
    None,
    Stopped,
    Running,
}

const LP_MODE: LpMode = LpMode::Running;

/// Whether to leave the HP power domains powered, see the module documentation.
const KEEP_HP_DOMAINS: bool = true;

const LP_WATCH: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_sleep_watch.elf"));

/// Where the watcher leaves its PMU snapshots, see the image's own documentation.
const DUMP_BASE: usize = 0x5010_e000;
const DUMP_MAGIC: [u32; 2] = [0x504d_5531, 0x504d_5532];
/// Registers of the PMU block a snapshot covers: `0x000..0x21c`.
const DUMP_WORDS: usize = 0x220 / 4;

/// Writes one line and lets the console drain.
///
/// The USB console drops whatever it cannot hand over within its own timeout, so
/// a report written back to back with the next one loses bytes; the pause is
/// what makes the post-mortem readable at all.
fn say(serial: &mut UsbSerialJtag, args: Arguments<'_>) {
    let _ = serial.write_fmt(args);
    delay::delay_ms(5);
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    // The host takes a moment to open the port after the chip restarts.
    for _ in 0..20_000_000u32 {
        core::hint::spin_loop();
    }

    // LP SRAM keeps its contents across the sleep and the reset that ends it,
    // but its clock gate and its reset line come out of power-on closed: reading
    // it before opening them stalls the bus, with no log and no reset to explain
    // it. `LpCore::init` would do this, but it also restarts the LP core, and the
    // record has to be read before that. Done before the clock tree takes the
    // peripheral.
    open_lp_sram(&dp.LP_AON_CLKRST);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);

    // SAFETY: the shared window is fixed in LP SRAM, which the always-on domain
    // keeps across the sleep and the reset that ends it.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };

    // The run before this one armed the RTC watchdog, and its configuration
    // lives in the always-on domain, so it is still counting. Take it down
    // before anything else: both the report below and the wait for a host take
    // longer than its timeout.
    disarm_rtc_watchdog();

    // The PMU record is read straight from the block: the LP core needs the
    // peripheral first, and the driver takes ownership of it below.
    let pmu_regs = unsafe { &*PMU::PTR };
    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };

    // `LP_STORE8[0]` is the bit `Pmu::deep_sleep` sets — and that the ROM reads —
    // to ask for the deep-sleep wake path; the sleep masks' status is read-only
    // and still holds whatever the last light sleep returned, so this bit is
    // what makes the wake cause trustworthy here.
    let woke_from_deep_sleep = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);

    let reset = reset_reason_code(Cpu::ProCpu);
    say(
        &mut serial,
        format_args!(
            "reset {reset:#x}, wake cause {:#x}, reject cause {:#x}",
            if woke_from_deep_sleep {
                pmu_regs.slp_wakeup_status0.read_bits()
            } else {
                0
            },
            pmu_regs.slp_wakeup_status1.read_bits(),
        ),
    );
    // A watchdog reset of the whole chip clears the PMU, so the PMU fields below
    // are only meaningful after a wake that left the always-on domain alone.
    let main_state = pmu_regs.main_state.read_bits();
    let power = pmu_regs.pwr_state.read_val();
    say(
        &mut serial,
        format_args!(
            "pmu: main {main_state:#x} (current {}, target {}, last {}), power hp {} lp {} backup {}",
            (main_state >> 25) & 0x7f,
            (main_state >> 18) & 0x7f,
            (main_state >> 11) & 0x7f,
            power.pmu_hp_pwr_st_state(),
            power.pmu_lp_pwr_st_state(),
            power.pmu_backup_st_state(),
        ),
    );
    say(
        &mut serial,
        format_args!(
            "watcher: {}, heartbeat {}, wakes {}, last tick {}, longest gap {}, starts {}, start tick {}, first wake {}, dumps {}",
            if shared.magic() == LP_MAGIC {
                "ran"
            } else {
                "did not run"
            },
            shared.heartbeat(),
            shared.wake_count(),
            u64::from(shared.slot(1)) << 32 | u64::from(shared.slot(0)),
            shared.slot(2),
            shared.slot(3),
            shared.slot(4),
            shared.slot(5),
            shared.slot(12),
        ),
    );
    say(
        &mut serial,
        format_args!(
            "watcher sample: main {:#x}, power {:#x}, transitions {:#x}, status0 {:#x}",
            shared.slot(8),
            shared.slot(9),
            shared.slot(10),
            shared.slot(11),
        ),
    );
    for (index, magic) in DUMP_MAGIC.iter().enumerate() {
        let base = DUMP_BASE + index * 0x800;
        // SAFETY: the watcher writes its snapshots into LP SRAM, below the
        // shared window; the magic is written last.
        let complete = unsafe { core::ptr::read_volatile((base + 0x400) as *const u32) };
        if complete != *magic {
            continue;
        }
        say(
            &mut serial,
            format_args!(
                "pmu dump {}:",
                if index == 0 {
                    "as it got stuck"
                } else {
                    "last"
                }
            ),
        );
        for line in 0..DUMP_WORDS.div_ceil(16) {
            let mut text = [b' '; 16 * 9];
            for word in 0..16 {
                // SAFETY: as above; the snapshot is complete.
                let value = unsafe {
                    core::ptr::read_volatile((base + (line * 16 + word) * 4) as *const u32)
                };
                for (digit, byte) in text[word * 9..word * 9 + 8].iter_mut().enumerate() {
                    *byte = b"0123456789abcdef"[((value >> (28 - 4 * digit)) & 0xf) as usize];
                }
            }
            // SAFETY: every byte written above is ASCII.
            let text = unsafe { core::str::from_utf8_unchecked(&text) };
            say(
                &mut serial,
                format_args!("  {:#05x}: {text}", line * 16 * 4),
            );
        }
    }

    // The watchdog reset that ended a sleep which never woke: stop here rather
    // than sleeping again, so the record stays readable.
    if reset == RESET_SYS_RWDG {
        say(&mut serial, format_args!("the watchdog ended the sleep"));
        loop {
            delay::delay_ms(1_000);
        }
    }

    if woke_from_deep_sleep && pmu_regs.slp_wakeup_status0.read_bits() & Wakeup::TIMER0.bits() != 0
    {
        say(
            &mut serial,
            format_args!("the HP core was woken by the RTC timer"),
        );
        let mut beat = 0u32;
        loop {
            beat = beat.wrapping_add(1);
            say(&mut serial, format_args!("alive {beat}"));
            delay::delay_ms(1_000);
        }
    }

    let pmu_block = match LP_MODE {
        LpMode::None => dp.PMU,
        LpMode::Stopped | LpMode::Running => {
            let mut lp = LpCore::init(
                dp.LP_PERI,
                dp.LP_SYS,
                dp.PMU,
                clocks.lp(),
                Config::default(),
            );
            if let Err(error) = lp.load_elf(LP_WATCH) {
                say(&mut serial, format_args!("watcher: load failed: {error:?}"));
                loop {
                    delay::delay_ms(1_000);
                }
            }
            if let Err(error) = lp.start() {
                say(
                    &mut serial,
                    format_args!("watcher: start failed: {error:?}"),
                );
                loop {
                    delay::delay_ms(1_000);
                }
            }
            delay::delay_ms(20);
            if LP_MODE == LpMode::Stopped {
                let before = shared.heartbeat();
                lp.stop();
                delay::delay_ms(20);
                say(
                    &mut serial,
                    format_args!(
                        "watcher: {:?}, heartbeat {before} -> {} across the sleep request",
                        lp.status(),
                        shared.heartbeat(),
                    ),
                );
            } else {
                say(
                    &mut serial,
                    format_args!(
                        "watcher: {:?}, heartbeat {}",
                        lp.status(),
                        shared.heartbeat()
                    ),
                );
            }
            let (_, _, pmu_block) = lp.release();
            pmu_block
        }
    };

    let pmu = Pmu::init(pmu_block, dp.LP_TIMER, &clocks);
    if LP_MODE != LpMode::None {
        // The same timer event wakes the LP core too, so the watcher can record
        // when it happened.
        pmu.wakeup_lp_core(Wakeup::TIMER0);
    }
    pmu.wakeup_timer(SLEEP_US);
    arm_rtc_watchdog(pmu.slow_hz() * 5);
    // The HP's own view of the RTC timer at the moment it goes under, so the
    // watcher's timestamps can be compared with it.
    let before = pmu.timer_ticks();
    shared.set_slot(6, before as u32);
    shared.set_slot(7, (before >> 32) as u32);
    say(
        &mut serial,
        format_args!(
            "deep sleeping {SLEEP_US} us from tick {before}, state {:#x}, lp mode {LP_MODE:?}",
            pmu.main_state(),
        ),
    );
    let mut deep = DeepSleep::new().keep_watchdog_running();
    if KEEP_HP_DOMAINS {
        deep = deep.keep_hp_domains();
    }
    if LP_MODE != LpMode::None {
        deep = deep.with_lp_peripherals();
    }
    pmu.deep_sleep(Wakeup::TIMER0, deep);
}

/// Opens the LP SRAM clock gate and releases its reset line, which is what any
/// HP-side access to LP SRAM needs.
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
///
/// It only counts if the always-on domain has a clock, which is what
/// [`Pmu::deep_sleep`] arranges before it powers the crystal down. Stage 0 resets
/// the whole system (`RTC_WDT_STG0` = 4), the strongest action the RTC watchdog
/// has here: anything less leaves the LP domain — and the PMU state machine
/// inside it — as it was, so a sleep that got stuck stays stuck.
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
        // `PAUSE_IN_SLP` (bit 9) stays clear so the counter keeps going through
        // the sleep, and stage 0's hold value is multiplied by an eFuse-selected
        // factor (`WDT_DELAY_SEL`), so the real timeout is `ticks << (1 + sel)`:
        // the five seconds below are a floor, not a bound.
        let wdt_en = 1 << 31;
        let stg0_reset_system = 4 << 28;
        let sys_reset_length = 1 << 13;
        let reset_en = (1 << 11) | (1 << 10);
        wdt.config0
            .write_bits(wdt_en | stg0_reset_system | sys_reset_length | reset_en);
        wdt.config1.write_bits(ticks);
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
        wdt.feed.write_bits(esp32p4_hal::pac::lp_wdt::Feed::FEED);
    }
}
