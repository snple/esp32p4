//! A light sleep that powers the top domain down, and a way back if it does not.
//!
//! `PD_TOP` is the domain the HP peripherals, the ROM access path and the cache
//! controllers live in. Powering it down in a light sleep is what
//! [`pau::retain_system`](esp32p4_hal::pau::retain_system) is for: the copies it
//! describes are the only thing standing between the wake and a reset domain.
//! The first attempt at it hung the chip with nothing to recover it, so this
//! example is built to survive its own failures:
//!
//! - the RTC watchdog is left counting (`LightSleep::keep_watchdog_running`), so
//!   a sleep that never comes back ends in a reset three seconds later instead
//!   of a board that has to be unplugged;
//! - a record in LP SRAM says which round was in flight, so the boot after the
//!   reset can tell "never woke" from "woke and died on the way back", and skips
//!   a round that already killed one boot.
//!
//! The rounds, one boot each:
//!
//! | Round | Domain | List | Result |
//! |-------|--------|------|--------|
//! | 0 | kept | peripherals only | `done` — a copy-only list is a no-op on a live chip |
//! | 1 | kept | cache only | killed the boot, after the watchdog had been disarmed |
//! | 2 | down | cache only | killed the boot |
//! | 3 | down | peripherals only | killed the boot |
//! | 4 | down | everything | killed the boot |
//!
//! Rounds 0 and 1 answer whether the list itself is right; they are what the
//! earlier runs of this example measured, and the current table keeps the three
//! domain-down combinations. Measured overall (`failed=0x7`, `done=0`):
//! **the list does not make a `PD_TOP` light sleep come back.** What the die
//! needs on top of it is in the roadmap's `pmu` backlog — ESP-IDF powers the CPU
//! down along with the domain and returns through the HP ROM with an MSPI repair
//! it keeps in RTC memory.
//!
//! Round 1 is worth keeping in mind for a different reason: the cache group's
//! invalidate drops the L1 lines that hold the stack, so a list is only ever safe
//! on a domain that really went down.
//!
//! `MCPWM0.TIMER0_CFG0` is the witness: a peripheral nothing else in this program
//! touches, whose marker survives a sleep that keeps the domain and cannot
//! survive one that takes it down.
//!
//! The host sees the console re-enumerate across a sleep (the USB Serial/JTAG
//! block is in the domain under test), and a report written while nobody has the
//! port open is dropped, so attach `espflash monitor` once the run is over — the
//! table is reprinted every two seconds.
//!
//! The record outlives a flash (it is in LP SRAM, and a reset does not clear
//! it), which is what makes a half-finished run resumable — and what means a
//! round that already killed a boot is never retried. Bump [`RECORD_MAGIC`] to
//! start the table from round 0 again.
//!
//! ```text
//! cargo build --release --bin pd_top_sleep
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
use esp32p4_hal::pau::{self, Retention};
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Descriptors and their buffers. The state machine reads this with the CPU
/// stopped, and it has to survive the sleep — HP RAM is outside the domain
/// under test, so it does.
static mut SCRATCH: [u32; 1280] = [0; 1280];

/// How long each sleep lasts.
const SLEEP_US: u64 = 200_000;
/// The watchdog's timeout, comfortably longer than the sleep.
const WDT_MS: u64 = 3_000;

/// `MCPWM0`: the witness. Its registers are in `PD_TOP` and nothing else here
/// drives it.
const MCPWM0_BASE: u32 = 0x500c_0000;
const TIMER0_CFG0: u32 = 0x04;
const TIMER0_CFG1: u32 = 0x08;
/// Markers chosen inside the bits the two registers implement (`0x03ffffff`
/// and `0x0000001f`, measured in `pau_backup`).
const FIRST: u32 = 0x03ab_cdef;
const SECOND: u32 = 0x0000_000d;

/// What one round's retention list is built from.
type List = fn(&mut Retention<'_>);

/// The rounds, in order: a name, `LightSleep::without_top`, and the list.
const ROUNDS: [(&str, bool, List); 3] = [
    ("PD_TOP powered down, cache only", true, pau::retain_cache),
    (
        "PD_TOP powered down, peripherals only",
        true,
        pau::retain_peripherals,
    ),
    ("PD_TOP powered down, the whole list", true, pau::retain_system),
];

/// Where the record lives: LP SRAM, which no HP domain affects and which the
/// boot chain does not clear.
const RECORD: usize = 0x5010_f800;
const RECORD_MAGIC: u32 = 0x5044_5433;

#[main]
fn main() -> ! {
    // Before anything slow: the boot this one follows may have been reset by the
    // watchdog, and it is still counting.
    disarm_watchdog();

    let dp = Peripherals::take().unwrap();
    let mut serial = console();
    delay::delay_ms(300);
    open_lp_sram(&dp.LP_AON_CLKRST);

    let mut record = Record::take();

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    // The round the boot before this one was inside when it died.
    if record.in_flight != 0 {
        let round = record.in_flight - 1;
        record.failed |= 1 << round;
        record.in_flight = 0;
        record.save();
        let _ = writeln!(
            serial,
            "round {round} ({}) did not come back: reset {:?} after the watchdog",
            ROUNDS[round as usize].0,
            reset_reason(Cpu::ProCpu)
        );
    }

    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {:#x}, state {:#x}, done {:#x}, failed {:#x}",
        reset_reason(Cpu::ProCpu),
        pmu.wake_cause().bits(),
        pmu.main_state(),
        record.done,
        record.failed
    );

    for (index, &(name, top, list)) in ROUNDS.iter().enumerate() {
        let bit = 1u32 << index;
        if record.done & bit != 0 || record.failed & bit != 0 {
            continue;
        }
        let _ = writeln!(serial, "round {index}: {name}, sleeping {SLEEP_US} us");
        delay::delay_ms(100);

        open_witness_clock();
        write_witness(FIRST, SECOND);

        // The list the round's sleep will run. Rebuilt every round: the previous
        // one's buffers may have been overwritten by a domain that came back
        // reset.
        // SAFETY: this program is the only user of the scratch area, and one
        // `Retention` over it is alive at a time.
        let scratch = unsafe { &mut *core::ptr::addr_of_mut!(SCRATCH) };
        let mut retention = Retention::new(scratch);
        list(&mut retention);

        record.in_flight = index as u32 + 1;
        record.save();

        pmu.wakeup_timer(SLEEP_US);
        arm_watchdog(pmu.timer_hz() / 1_000 * WDT_MS as u32);
        let mut config = LightSleep::new().keep_watchdog_running();
        if top {
            config = config.without_top();
        }
        let cause = pmu.light_sleep_retaining(Wakeup::TIMER0, config, &mut retention);

        // Everything in the domain came back reset, and the console with it: the
        // old handle would still write into a block that is no longer clocked the
        // way it was. The watchdog stays armed until all of this has run — a
        // restore that leaves the program executing nonsense dies here, not
        // inside the sleep.
        serial = console();
        open_witness_clock();

        let witness = read_witness();
        disarm_watchdog();
        let kept = witness == (FIRST, SECOND);
        record.in_flight = 0;
        record.done |= bit;
        record.save();
        let _ = writeln!(
            serial,
            "round {index}: cause {:#x}, witness {:#010x}/{:#010x} ({})",
            cause.bits(),
            witness.0,
            witness.1,
            if top {
                // A domain that really went down comes back with the witness
                // reset; one that stayed powered keeps it.
                if kept {
                    "DOMAIN STAYED UP"
                } else {
                    "domain was off, as asked"
                }
            } else if kept {
                "kept, as asked"
            } else {
                "THE LIST LOST IT"
            }
        );
    }

    // Reprint the outcome: a line written while the host is still reattaching is
    // lost, and there is nothing else to do here.
    let mut beats = 0u32;
    loop {
        let _ = writeln!(
            serial,
            "report {}: done {:#x}, failed {:#x}, reset {:?}",
            beats,
            record.done,
            record.failed,
            reset_reason(Cpu::ProCpu)
        );
        beats = beats.wrapping_add(1);
        delay::delay_ms(2_000);
    }
}

/// The console, freshly initialised.
///
/// After a sleep that takes `PD_TOP` down the block is back at its reset
/// defaults — the clock gate, the PHY and the interrupt masks all have to be
/// set again. The escapes are the honest ones: the register block is a fixed
/// address, and the only instance that holds the peripheral handle is the one
/// this replaces.
fn console() -> UsbSerialJtag {
    // SAFETY: the console is the only user of the USB Serial/JTAG block.
    unsafe {
        UsbSerialJtag::init(
            Peripherals::steal().USB_DEVICE,
            &esp32p4_pac::HP_SYS_CLKRST::steal(),
            &esp32p4_pac::LP_AON_CLKRST::steal(),
        )
    }
}

/// The record one boot leaves for the next.
#[repr(C)]
struct Record {
    magic: u32,
    /// The round the current boot is inside, plus one; zero once it is done.
    in_flight: u32,
    /// Rounds that finished, one bit each.
    done: u32,
    /// Rounds a boot died in, one bit each.
    failed: u32,
}

impl Record {
    fn take() -> Self {
        // SAFETY: LP SRAM is not used by anything else in this program, and its
        // clock gate is open by now.
        let raw = unsafe { &*(RECORD as *const Self) };
        let record = Self {
            magic: raw.magic,
            in_flight: raw.in_flight,
            done: raw.done,
            failed: raw.failed,
        };
        if record.magic == RECORD_MAGIC {
            record
        } else {
            Self {
                magic: RECORD_MAGIC,
                in_flight: 0,
                done: 0,
                failed: 0,
            }
        }
    }

    fn save(&self) {
        // SAFETY: as above; every round writes the whole record before sleeping.
        unsafe {
            let raw = &mut *(RECORD as *mut Self);
            raw.magic = self.magic;
            raw.in_flight = self.in_flight;
            raw.done = self.done;
            raw.failed = self.failed;
        }
    }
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

/// Opens `MCPWM0`'s clock gate and takes the block out of reset.
///
/// A store to a peripheral whose clock is gated takes a bus error on this chip,
/// and a domain that came back reset has the gate closed again.
fn open_witness_clock() {
    // SAFETY: `ClockTree` is not used for this block; these are the only writes
    // to its gates.
    let clkrst = unsafe { &*esp32p4_pac::HP_SYS_CLKRST::PTR };
    clkrst.soc_clk_ctrl2.set_reg_mcpwm0_apb_clk_en();
    clkrst.hp_rst_en1.set_reg_rst_en_pwm0();
    clkrst.hp_rst_en1.clr_reg_rst_en_pwm0();
    clkrst.peri_clk_ctrl20.write_reg_mcpwm0_clk_div_num(0);
    clkrst.peri_clk_ctrl20.set_reg_mcpwm0_clk_en();
}

fn write_witness(first: u32, second: u32) {
    // SAFETY: the block's clock and bus clock are on, and nothing else drives it.
    unsafe {
        let base = MCPWM0_BASE as *mut u32;
        base.add(TIMER0_CFG0 as usize / 4).write_volatile(first);
        base.add(TIMER0_CFG1 as usize / 4).write_volatile(second);
    }
}

fn read_witness() -> (u32, u32) {
    // SAFETY: as above.
    unsafe {
        let base = MCPWM0_BASE as *const u32;
        (
            base.add(TIMER0_CFG0 as usize / 4).read_volatile(),
            base.add(TIMER0_CFG1 as usize / 4).read_volatile(),
        )
    }
}

/// The RTC watchdog's register block and the words the arming sequence needs;
/// the driver has no wrapper for it (`wdt_sleep` carries the same code).
const LP_WDT: usize = 0x5011_6000;
const WDT_WPROTECT: usize = LP_WDT + 0x18;
const WDT_CONFIG0: usize = LP_WDT;
const WDT_CONFIG1: usize = LP_WDT + 0x04;
const WDT_FEED: usize = LP_WDT + 0x14;
/// `LP_AON_CLKRST.LP_RST_EN`, whose `RST_EN_LP_WDT` bit holds the block in reset.
const LP_AON_CLKRST_LP_RST_EN: usize = 0x5011_1000 + 0x00c;
const RST_EN_LP_WDT: u32 = 1 << 6;

fn disarm_watchdog() {
    // SAFETY: fixed MMIO blocks; the sequence is the vendor HAL's
    // `wdt_hal_write_protect_disable` + `wdt_hal_disable` + protect again.
    poke(WDT_WPROTECT, 0x50d8_3aa1);
    poke(WDT_CONFIG0, 0);
    poke(WDT_WPROTECT, 0);
    poke(WDT_FEED, 1);
}

/// Arms the RTC watchdog so that stage 0 resets the whole HP system, which is
/// what a sleep that never completes needs.
fn arm_watchdog(ticks: u32) {
    // SAFETY: fixed MMIO blocks, and the sequence is the vendor HAL's
    // `wdt_hal_init` + `wdt_hal_config_stage` + `wdt_hal_enable`.
    unsafe {
        let rst = LP_AON_CLKRST_LP_RST_EN as *mut u32;
        rst.write_volatile(rst.read_volatile() & !RST_EN_LP_WDT);
    }
    poke(WDT_WPROTECT, 0x50d8_3aa1);
    poke(WDT_CONFIG0, 0);
    poke(WDT_CONFIG1, 0);
    poke(WDT_FEED, 1);
    poke(
        WDT_CONFIG0,
        (1 << 31)    // WDT_EN
            | (3 << 28) // STG0 = RESET_SYSTEM
            | (7 << 13) // SYS_RESET_LENGTH = 3.2 µs
            | (1 << 11) // PROCPU_RESET_EN
            | (1 << 10), // APPCPU_RESET_EN
    );
    poke(WDT_CONFIG1, ticks >> 1);
    poke(WDT_WPROTECT, 0);
    poke(WDT_FEED, 1);
}

fn poke(address: usize, value: u32) {
    // SAFETY: a fixed register.
    unsafe { (address as *mut u32).write_volatile(value) }
}
