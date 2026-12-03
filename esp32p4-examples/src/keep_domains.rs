//! What a deep sleep that keeps a power domain actually keeps.
//!
//! `DeepSleep::keeping(Keep)` decides which domains survive the sleep. Reading
//! `PMU_HP_SLEEP_DIG_POWER` back proves the *mask* reached the state machine;
//! whether the contents of a domain are still there afterwards is a different
//! question, and this example answers it with two witnesses:
//!
//! | Witness | Where | Domain |
//! |---------|-------|--------|
//! | a magic word and its complement | RAM, just above the stack | `PD_HP_MEM` |
//! | `MCPWM0.TIMER0_CFG0` | an HP peripheral the boot ROM never touches | `PD_TOP` |
//!
//! Each round writes both, sleeps 1 s and reads them back in the boot that
//! follows. The verdicts land in LP SRAM, which no domain of the HP side
//! affects, and the table is reprinted on a timer so a report that arrives while
//! the host is still reattaching is not lost.
//!
//! # Measured result
//!
//! Every round reports both witnesses as reset, `Keep::ALL` included. A deep
//! sleep's destination state is `LP_SLEEP`, and `HP_SLEEP_DIG_POWER` — the
//! register `DeepSleep::keeping` writes — describes the *transient* `HP_SLEEP`
//! state, which the state machine leaves again on its way to `LP_SLEEP`. There
//! is no register that keeps an HP domain up in `LP_SLEEP`, so the HP bits of
//! `Keep` shape the switch rather than the sleep.
//!
//! The one that does reach the destination state is `LP_PERIPHERALS`: it writes
//! `LP_SLEEP_LP_DIG_POWER`, and `wdt_sleep` shows the difference it makes (the
//! RTC watchdog counts only when that domain is kept).
//!
//! The two lessons cost a round each and are easy to repeat:
//!
//! - a marker in RAM has to go through the L1 data cache first
//!   (`cache::writeback`) — a plain store only reaches the cache, and the cache
//!   lives in `PD_TOP`, so it would be lost even by a sleep that keeps the RAM;
//! - `_stack_start + 0x100` looks free but is not: the boot chain writes there
//!   (a plain reset replaces a marker put there).
//!
//! ```text
//! cargo run --release --bin keep_domains
//! -->
//!   Keep::NONE             : ram CUT , pwm CUT      (0xf7d95f2e/…/0x0000ff00)
//!   Keep::PD_HP_MEM        : ram CUT , pwm CUT      (0xf3d15f2e/…/0x0000ff00)
//!   Keep::PD_TOP           : ram CUT , pwm CUT
//!   Keep::PD_HP_MEM|PD_TOP : ram CUT , pwm CUT
//!   Keep::ALL              : ram CUT , pwm CUT
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::cache;
use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{DeepSleep, Keep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// The rounds, in the order they are run. Anything usable has to keep
/// `PD_HP_MEM`: the stack lives there, and the boot that follows the sleep
/// zeroes its own `.bss`/stack before `main`.
const ROUNDS: [(Keep, &str); 5] = [
    (Keep::NONE, "Keep::NONE"),
    (Keep::PD_HP_MEM, "Keep::PD_HP_MEM"),
    (Keep::PD_TOP, "Keep::PD_TOP"),
    (
        Keep::PD_HP_MEM.union(Keep::PD_TOP),
        "Keep::PD_HP_MEM|PD_TOP",
    ),
    (Keep::ALL, "Keep::ALL"),
];

/// How long each round sleeps, in milliseconds.
const SLEEP_MS: u64 = 1_000;

const RAM_MAGIC: u32 = 0x5241_4d31;
const PWM_MAGIC: u32 = 0x03ab_cdef;

/// The record this example keeps across the sleeps: which round is next and what
/// each one ended in.
const RECORD: usize = 0x5010_f800;
const RECORD_MAGIC: u32 = 0x4b44_4d31;


#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    let mut record = Record::take();

    // The verdict of the round this boot just ended. The witnesses are read
    // before anything else runs: nothing in this program writes them, but the
    // boot chain is not this program.
    // Every boot with a round behind it reads the witnesses: the reset reason
    // turned out not to be a usable "this boot came from the sleep" test (`PD_TOP`
    // cut and everything kept report different ones), and a round whose verdict
    // is missing answers nothing.
    if record.round > 0 && record.round as usize <= ROUNDS.len() {
        let round = record.round as usize - 1;
        open_witness_clock(false);
        record.witnesses[round] = read_witnesses();
        record.save();
        let _ = writeln!(
            serial,
            "round {round} ({}), reset {:?}: ram {:#x}/{:#x}, pwm {:#x}",
            ROUNDS[round].1,
            reset_reason(Cpu::ProCpu),
            record.witnesses[round][0],
            record.witnesses[round][1],
            record.witnesses[round][2]
        );
    }

    if record.round as usize >= ROUNDS.len() {
        loop {
            report(&record, &mut serial);
            delay::delay_ms(2_000);
        }
    }

    let round = record.round as usize;
    let _ = writeln!(
        serial,
        "round {round} ({}): writing the two witnesses and sleeping {SLEEP_MS} ms",
        ROUNDS[round].1
    );
    open_witness_clock(true);
    plant_witnesses();
    let _ = writeln!(
        serial,
        "  planted; read back immediately: ram {:#x}, pwm {:#x}",
        peek_witness_ram(),
        peek_witness_pwm()
    );
    pmu.wakeup_timer(SLEEP_MS * 1_000);
    record.round += 1;
    record.save();
    delay::delay_ms(200);
    pmu.deep_sleep(Wakeup::TIMER0, DeepSleep::new().keeping(ROUNDS[round].0));
}

fn report(record: &Record, serial: &mut UsbSerialJtag) {
    // The address the RAM witness uses, so a reader can check it out of band.
    let _ = writeln!(
        serial,
        "results (RAM witness at {:#x}):",
        witness_address()
    );
    for (index, (_, name)) in ROUNDS.iter().enumerate() {
        let words = record.witnesses[index];
        let _ = writeln!(
            serial,
            "  {name:<24}: ram {}, pwm {} ({:#x}/{:#x}/{:#x})",
            verdict(words[0] == RAM_MAGIC && words[1] == !RAM_MAGIC),
            verdict(words[2] == PWM_MAGIC),
            words[0],
            words[1],
            words[2]
        );
    }
}

fn verdict(kept: bool) -> &'static str {
    if kept {
        "kept"
    } else {
        "CUT "
    }
}

/// The RAM witness sits in a hole nothing else uses.
///
/// It is not "just above the stack", which would be the obvious choice: the boot
/// chain writes there too (measured — a plain reset already replaces a word at
/// `_stack_start + 0x100`). `0x4FF6_0000` is above this image and below the
/// 2nd-stage bootloader's staging area at `0x4FFA_B2C0`, and a marker put there
/// survives a reset untouched.
const fn witness_address() -> usize {
    0x4FF6_0000
}

/// Opens `MCPWM0`'s clock gate and its APB interface.
///
/// A store to a peripheral whose clock is gated takes a bus error on this chip
/// (`TRAP_CAUSE` = store access fault), so the witness register cannot be
/// touched before this runs. The reset pulse is only needed to *write*; a read
/// would lose the very value it is looking for.
fn open_witness_clock(pulse_reset: bool) {
    // SAFETY: `ClockTree` owns the block from here on and only borrows it for
    // its own register writes, exactly as the GPIO driver does.
    let clkrst = unsafe { &*esp32p4_pac::HP_SYS_CLKRST::PTR };
    // The bus clock is the one a register access needs; without it the store
    // faults before the peripheral clock matters.
    clkrst.soc_clk_ctrl2.set_reg_mcpwm0_apb_clk_en();
    if pulse_reset {
        clkrst.hp_rst_en1.set_reg_rst_en_pwm0();
        clkrst.hp_rst_en1.clr_reg_rst_en_pwm0();
    }
    clkrst.peri_clk_ctrl20.write_reg_mcpwm0_clk_div_num(0);
    clkrst.peri_clk_ctrl20.set_reg_mcpwm0_clk_en();
}

fn plant_witnesses() {
    // SAFETY: the address is a free word of L2MEM and the register is a plain
    // configuration word of a peripheral this program never enables.
    unsafe {
        let ram = witness_address() as *mut u32;
        ram.write_volatile(RAM_MAGIC);
        ram.add(1).write_volatile(!RAM_MAGIC);
        (&*esp32p4_pac::MCPWM0::PTR)
            .timer0_cfg0
            .write_bits(PWM_MAGIC);
    }
    // The store lands in the L1 data cache, which is itself in `PD_TOP`: without
    // this writeback a sleep that cuts `PD_TOP` would lose the witness in the
    // cache and read as if `PD_HP_MEM` had been cut as well.
    cache::writeback(witness_address() as *const core::ffi::c_void, 8);
}

fn peek_witness_ram() -> u32 {
    cache::invalidate(witness_address() as *const core::ffi::c_void, 8);
    // SAFETY: a fixed RAM word.
    unsafe { (witness_address() as *const u32).read_volatile() }
}

fn peek_witness_pwm() -> u32 {
    // SAFETY: the clock was opened by the caller.
    unsafe { (&*esp32p4_pac::MCPWM0::PTR).timer0_cfg0.read_bits() }
}

/// Reads the two witnesses back, as raw words.
fn read_witnesses() -> [u32; 3] {
    // Drop whatever the boot left in the cache so the words below come from RAM.
    cache::invalidate(witness_address() as *const core::ffi::c_void, 8);
    // SAFETY: as in `plant_witnesses`.
    unsafe {
        let ram = witness_address() as *const u32;
        [
            ram.read_volatile(),
            ram.add(1).read_volatile(),
            (&*esp32p4_pac::MCPWM0::PTR).timer0_cfg0.read_bits(),
        ]
    }
}

/// The state this example carries across the sleeps: which round is next and
/// the words each finished round left in the two witnesses.
struct Record {
    round: u32,
    witnesses: [[u32; 3]; ROUNDS.len()],
}

impl Record {
    fn take() -> Self {
        // SAFETY: `RECORD` is a fixed word in LP SRAM, outside every image this
        // crate links and below the shared window. No `Keep` bit reaches it.
        let read = |index: usize| unsafe { ((RECORD + 4 * index) as *const u32).read_volatile() };
        if read(0) != RECORD_MAGIC {
            let record = Self {
                round: 0,
                witnesses: [[0; 3]; ROUNDS.len()],
            };
            record.save();
            return record;
        }
        let mut witnesses = [[0; 3]; ROUNDS.len()];
        for (index, words) in witnesses.iter_mut().enumerate() {
            for (word, value) in words.iter_mut().enumerate() {
                *value = read(2 + 3 * index + word);
            }
        }
        Self {
            round: read(1),
            witnesses,
        }
    }

    fn save(&self) {
        // SAFETY: as in `take`.
        unsafe {
            ((RECORD + 4) as *mut u32).write_volatile(self.round);
            for (index, words) in self.witnesses.iter().enumerate() {
                for (word, value) in words.iter().enumerate() {
                    ((RECORD + 8 + 4 * (3 * index + word)) as *mut u32).write_volatile(*value);
                }
            }
            (RECORD as *mut u32).write_volatile(RECORD_MAGIC);
        }
    }
}
