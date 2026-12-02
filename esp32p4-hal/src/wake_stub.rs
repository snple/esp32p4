//! Code that runs between a wake and the boot.
//!
//! ESP-IDF's deep-sleep wake stub hooks a ROM entry point, and this chip does
//! not have one: `ESP_ROM_SUPPORT_DEEP_SLEEP_WAKEUP_STUB` is not defined for the
//! ESP32-P4, and the ROM header has no `esp_rom_set_rtc_wake_addr`. What the P4
//! has instead is a reset-vector select: `LP_AON_CLKRST.HPCPU_RESET_CTRL0`
//! (`0x5011_1014`) bit 15 chooses where the HP core starts after a reset —
//! `1` (the default) is the HP ROM at `0x4FC00000`, `0` is LP SRAM at
//! `0x5010_8000`. Turning it off makes the core run whatever sits in LP SRAM
//! before the ROM, and LP SRAM is in the always-on domain, so its contents
//! survive the sleep.
//!
//! ```text
//! deep sleep ──wake──▶ HP core starts at 0x5010_8000 (LP SRAM)
//!                        │  the stub: sample, record, decide
//!                        ▼
//!                      clear bit 15, jump to 0x4FC00000 ──▶ ROM ──▶ app
//! ```
//!
//! # What the stub has to look like
//!
//! The image is placed verbatim at [`IMAGE_BASE`] and entered with the registers
//! the reset leaves, so it has to:
//!
//! - set its own stack pointer — there is none yet, and it must point into LP
//!   SRAM, because the flash cache and every HP memory are not usable before the
//!   ROM brings them up;
//! - avoid calling into the application: nothing else is loaded, and flash is
//!   not readable yet;
//! - clear bit 15 of [`RESET_CTRL0`] (or the next CPU reset starts here again,
//!   which after the ROM's own reset is a loop) and jump to [`ROM_ENTRY`] unless
//!   it wants to end the boot, for example by starting another sleep.
//!
//! [`install`] only copies the image and switches the vector; the image itself
//! is a `const` byte array, which is assembled from `esp32p4-wake-stub.S` in the
//! workspace root — `cargo xtask stub-image` reassembles it and rewrites the
//! array, and fails when the two have drifted apart. An image has to be linked at [`IMAGE_BASE`], which is the same 32 KB
//! LP SRAM an LP core image occupies — a stub and an LP core program cannot
//! both live at [`IMAGE_BASE`], because both are entered there.
//!
//! # What it does not do
//!
//! It cannot bring the application back: a deep-sleep wake is still a reset of
//! the core, the HP domain comes up empty, and the stub has no way to restore
//! what was there — that is the `PAU` backup path, a separate module. What it
//! can do is stay in LP SRAM for as long as it likes and send the core back to
//! sleep, which [`install_sleeping`] uses to run several sleep periods before
//! one boot: see [`install_sleeping`] for the sequence and the table it walks.
//!
//! The re-sleep also has no watchdog behind it. If nothing wakes the chip
//! again — the timer was mis-armed, the counter it computes from is wrong — the
//! core parks in the image's `park` loop and stays there until the power is
//! cycled.

use esp32p4_pac::{LP_AON_CLKRST, lp_timer, pmu};

use crate::pmu::{
    DCDC_DONE_FORCE, DCDC_OFF_REQ, DCDC_TAKEOVER_VSET, HP_ACTIVE_DBIAS, HP_LDO_TAKEOVER_DBIAS,
};

/// Where the HP core starts when [`RESET_CTRL0`]'s vector select is clear.
pub const IMAGE_BASE: usize = 0x5010_8000;
/// Where the HP core starts when it is set — the mask ROM.
pub const ROM_ENTRY: usize = 0x4fc0_0000;
/// `LP_AON_CLKRST.HPCPU_RESET_CTRL0`.
pub const RESET_CTRL0: usize = 0x5011_1014;
/// The vector select: `1` is [`ROM_ENTRY`], `0` is [`IMAGE_BASE`].
pub const STAT_VECTOR_SEL: u32 = 1 << 15;

/// Largest image the stub area can hold.
///
/// It runs from the bottom of LP SRAM up to the shared window the LP core uses
/// (`0x5010_fc00`), leaving the 4 KB below it for a stack.
pub const IMAGE_MAX_LEN: usize = 0x5010_f000 - IMAGE_BASE;

/// Points the HP core's reset vector at LP SRAM and copies `image` there.
///
/// The image is entered after the next reset of the core — a wake from deep
/// sleep is one — so the caller installs it before requesting a sleep.
///
/// # Safety
///
/// - `image` must be linked at [`IMAGE_BASE`] and obey every rule in the module
///   documentation; a stub that does not clear the vector select or never
///   reaches [`ROM_ENTRY`] leaves the chip unbootable until it is power-cycled.
/// - The LP SRAM clock gate has to be open: enable
///   `LP_AON_CLKRST.CK_EN_LP_RAM` and release `RST_EN_LP_RAM` first, or the copy
///   stalls the bus.
/// - Nothing else may use the LP SRAM the image occupies.
pub unsafe fn install(image: &[u8]) {
    assert!(
        image.len() <= IMAGE_MAX_LEN,
        "the stub image does not fit in LP SRAM"
    );
    assert!(!image.is_empty(), "an empty stub image would never boot");

    for (offset, byte) in image.iter().enumerate() {
        // SAFETY: the caller guarantees the range is free and the clock is on.
        unsafe { (IMAGE_BASE as *mut u8).add(offset).write_volatile(*byte) };
    }

    // The vector select is the last write: from here the next core reset starts
    // in the image above.
    let ctrl = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_hpcpu_reset_ctrl0;
    ctrl.modify_bits(|v| v & !STAT_VECTOR_SEL);
}

/// Points the reset vector back at the ROM, so the next boot ignores the stub.
pub fn disarm() {
    let ctrl = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_hpcpu_reset_ctrl0;
    ctrl.modify_bits(|v| v | STAT_VECTOR_SEL);
}

/// Whether the next core reset starts in LP SRAM rather than the ROM.
pub fn is_armed() -> bool {
    let ctrl = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_hpcpu_reset_ctrl0;
    ctrl.read_bits() & STAT_VECTOR_SEL == 0
}

/// Where the stub keeps its parameters, below the LP core's shared window.
const PARAMS: usize = 0x5010_e000;
/// The parameters block, in words.
const PARAM_WORDS: usize = 0x44 / 4;
/// Where the stub image ends and its operation table starts.
const TABLE_BASE: usize = IMAGE_BASE + STUB_LEN;

const PMU_BASE: usize = 0x5011_5000;
const LP_TIMER_BASE: usize = 0x5011_2000;

const OP_WRITE: u32 = 0;
const OP_OR: u32 = 1;
const OP_AND_NOT: u32 = 2;
const OP_SPIN: u32 = 3;

/// The stub program, assembled from `esp32p4-wake-stub.S` in the workspace
/// root by `cargo xtask stub-image`.
///
/// It counts the wake it was entered for, records it, and then either hands the
/// boot to the ROM (the count reached the limit) or starts another deep sleep:
/// re-arms the RTC timer one period further, hands the HP domain to the on-chip
/// regulator, cuts the converter, and raises the request. It ends parked — the
/// state machine powers the domain down under it.
///
/// The per-board part of that is the [`table`] the caller writes after the code:
/// `(op, address, value)` triples the program walks, so the sequence lives in
/// Rust (and in the PAC's field names) rather than in this listing.
const STUB: [u8; 324] = [
    0x37, 0xf1, 0x10, 0x50, 0x37, 0xe4, 0x10, 0x50, 0x83, 0x22, 0x04, 0x00, 0x93, 0x82, 0x12, 0x00,
    0x23, 0x20, 0x54, 0x00, 0x37, 0x53, 0x54, 0x53, 0x13, 0x03, 0x23, 0x54, 0x23, 0x22, 0x64, 0x00,
    0x03, 0x23, 0x84, 0x00, 0x63, 0xf0, 0x62, 0x10, 0x83, 0x23, 0xc4, 0x02, 0x13, 0x0e, 0x10, 0x00,
    0x23, 0xa0, 0xc3, 0x01, 0x83, 0x23, 0x44, 0x02, 0x03, 0xae, 0x03, 0x00, 0x83, 0x23, 0x84, 0x02,
    0x83, 0xae, 0x03, 0x00, 0x03, 0x2f, 0xc4, 0x00, 0x33, 0x0e, 0xee, 0x01, 0xb3, 0x3f, 0xee, 0x01,
    0x03, 0x2f, 0x04, 0x01, 0xb3, 0x8e, 0xee, 0x01, 0xb3, 0x8e, 0xfe, 0x01, 0x83, 0x23, 0x04, 0x02,
    0x03, 0xaf, 0x03, 0x00, 0x83, 0x2f, 0x44, 0x03, 0x93, 0xcf, 0xff, 0xff, 0x33, 0x7f, 0xff, 0x01,
    0x23, 0xa0, 0xe3, 0x01, 0x83, 0x23, 0xc4, 0x01, 0x23, 0xa0, 0xc3, 0x01, 0x83, 0x23, 0x04, 0x02,
    0xb3, 0xfe, 0xfe, 0x01, 0x23, 0xa0, 0xd3, 0x01, 0x83, 0x23, 0xc4, 0x02, 0x13, 0x0e, 0x10, 0x00,
    0x23, 0xa0, 0xc3, 0x01, 0x83, 0x23, 0x04, 0x02, 0x83, 0x2f, 0x44, 0x03, 0xb3, 0xee, 0xfe, 0x01,
    0x23, 0xa0, 0xd3, 0x01, 0x83, 0x23, 0x04, 0x03, 0x13, 0x0e, 0xf0, 0xff, 0x23, 0xa0, 0xc3, 0x01,
    0x83, 0x24, 0x44, 0x01, 0x03, 0x29, 0x84, 0x01, 0x63, 0x04, 0x09, 0x06, 0x83, 0xa2, 0x04, 0x00,
    0x03, 0xa3, 0x44, 0x00, 0x83, 0xa3, 0x84, 0x00, 0x93, 0x84, 0xc4, 0x00, 0x13, 0x09, 0xf9, 0xff,
    0x63, 0x82, 0x02, 0x02, 0x13, 0x0e, 0x10, 0x00, 0x63, 0x82, 0xc2, 0x03, 0x13, 0x0e, 0x20, 0x00,
    0x63, 0x86, 0xc2, 0x03, 0x13, 0x8e, 0x03, 0x00, 0x13, 0x0e, 0xfe, 0xff, 0xe3, 0x1e, 0x0e, 0xfe,
    0x6f, 0xf0, 0x9f, 0xfc, 0x23, 0x20, 0x73, 0x00, 0x6f, 0xf0, 0x1f, 0xfc, 0x03, 0x2e, 0x03, 0x00,
    0x33, 0x6e, 0x7e, 0x00, 0x23, 0x20, 0xc3, 0x01, 0x6f, 0xf0, 0x1f, 0xfb, 0x03, 0x2e, 0x03, 0x00,
    0x93, 0xc3, 0xf3, 0xff, 0x33, 0x7e, 0x7e, 0x00, 0x23, 0x20, 0xc3, 0x01, 0x6f, 0xf0, 0xdf, 0xf9,
    0x6f, 0x00, 0x00, 0x00, 0x83, 0x22, 0x84, 0x03, 0x03, 0xa3, 0x02, 0x00, 0x83, 0x23, 0xc4, 0x03,
    0x93, 0xc3, 0xf3, 0xff, 0x33, 0x73, 0x73, 0x00, 0x23, 0xa0, 0x62, 0x00, 0x03, 0x2e, 0x04, 0x04,
    0x67, 0x00, 0x0e, 0x00,
];
const STUB_LEN: usize = STUB.len();

/// Writes the stub that sleeps again, instead of the one that only records.
///
/// The stub counts each wake it is entered for. Until the count reaches
/// `wakes` it starts another deep sleep `period_us` after the previous one
/// expired; at `wakes` it clears the vector select and jumps to the ROM, so the
/// boot continues with the count left behind for the application to read.
///
/// The sleep it starts mirrors [`Pmu::deep_sleep`](crate::pmu::Pmu::deep_sleep)
/// for the parts that matter from `HP_ACTIVE`: the RTC timer is re-armed one
/// period further, the HP regulator takes the domain at a raised bias, the
/// converter's target is lowered and the converter is switched off, the PSRAM
/// channel is cut, the pads go to their sleep state and the request goes out.
/// What it does not do is stop the crystal or flush the cache: the cache holds
/// nothing (the domain was just powered back up and no code has run from flash),
/// and leaving the clock tree alone is the safer half of that trade.
///
/// # Safety
///
/// Same rules as [`install`], plus: `slow_hz` must be the LP slow clock the RTC
/// timer counts, and the caller must have opened the LP SRAM clock gate.
pub unsafe fn install_sleeping(period_us: u64, wakes: u32, slow_hz: u32) {
    let mut table = [0u32; 96];
    let mut len = 0;
    let mut push = |op: u32, address: usize, value: u32| {
        table[len] = op;
        table[len + 1] = address as u32;
        table[len + 2] = value;
        len += 3;
    };

    let regulator = PMU_BASE + 0x28;
    let bias = PMU_BASE + 0x18;
    let converter = PMU_BASE + 0x204;
    let psram = PMU_BASE + 0x1d0;

    // The regulator takes the domain at a raised bias, the converter is asked
    // for a lower target, and only then is the converter switched off: see
    // `Pmu::switch_to_hp_ldo` and `Pmu::shutdown_dcdc`.
    push(
        OP_AND_NOT,
        regulator,
        pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_MASK,
    );
    push(
        OP_OR,
        regulator,
        (HP_LDO_TAKEOVER_DBIAS << pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_OFFSET)
            | pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_XPD,
    );
    push(OP_AND_NOT, bias, pmu::HpActiveBias::HP_ACTIVE_DCM_VSET_MASK);
    push(
        OP_OR,
        bias,
        DCDC_TAKEOVER_VSET << pmu::HpActiveBias::HP_ACTIVE_DCM_VSET_OFFSET,
    );
    // The regulator needs its settling time before the converter goes away.
    push(OP_SPIN, 0, 40_000);
    push(OP_WRITE, converter, DCDC_OFF_REQ | DCDC_DONE_FORCE);
    push(
        OP_AND_NOT,
        regulator,
        pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_MASK,
    );
    push(
        OP_OR,
        regulator,
        HP_ACTIVE_DBIAS << pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_OFFSET,
    );
    // The PSRAM's channel is not needed while the domains are down.
    push(OP_AND_NOT, psram, PSRAM_RAIL_XPD);
    // An armed reject mask and the timer as the only wake-up source.
    push(OP_OR, PMU_BASE + 0x124, pmu::SlpWakeupCntl1::SLP_REJECT_EN);
    push(
        OP_WRITE,
        PMU_BASE + 0x128,
        crate::pmu::Wakeup::TIMER0.bits(),
    );
    // Pads to their sleep state, then the request.
    push(
        OP_OR,
        PMU_BASE + 0xe4,
        pmu::ImmPadHoldAll::TIE_HIGH_PAD_SLP_SEL,
    );
    push(OP_OR, PMU_BASE + 0x120, pmu::SlpWakeupCntl0::SLEEP_REQ);

    let ticks = period_us.saturating_mul(u64::from(slow_hz)) / 1_000_000;
    let params: [u32; PARAM_WORDS] = [
        0,                             // counter
        0,                             // magic, written by the stub
        wakes,                         // wake limit
        ticks as u32,                  // period, low
        (ticks >> 32) as u32,          // period, high
        TABLE_BASE as u32,             // table
        (len / 3) as u32,              // entries
        (LP_TIMER_BASE) as u32,        // TAR0 low
        (LP_TIMER_BASE + 0x4) as u32,  // TAR0 high
        (LP_TIMER_BASE + 0x14) as u32, // BUF0 low
        (LP_TIMER_BASE + 0x18) as u32, // BUF0 high
        (LP_TIMER_BASE + 0x10) as u32, // UPDATE
        (LP_TIMER_BASE + 0x34) as u32, // INT_CLR
        lp_timer::Tar0High::MAIN_TIMER_TAR_EN0,
        RESET_CTRL0 as u32,
        STAT_VECTOR_SEL,
        ROM_ENTRY as u32,
    ];

    // Everything the stub reads goes in **before** the vector is pointed at it:
    // `install` clears the vector as its last step, and a reset that landed
    // between that and the parameters would run the stub against whatever the
    // previous session left there.
    for (index, word) in table[..len].iter().enumerate() {
        // SAFETY: the caller guarantees the LP SRAM area is free and clocked.
        unsafe { ((TABLE_BASE + index * 4) as *mut u32).write_volatile(*word) };
    }
    for (index, word) in params.iter().enumerate() {
        // SAFETY: as above.
        unsafe { ((PARAMS + index * 4) as *mut u32).write_volatile(*word) };
    }
    // SAFETY: the caller guarantees the LP SRAM area is free and clocked.
    unsafe { install(&STUB) };
}

/// The count of wakes the stub has been entered for.
///
/// Read after a boot: it is the stub's own record, and it stays in LP SRAM.
pub fn wake_count() -> u32 {
    // SAFETY: a fixed LP SRAM word; the caller opened its clock gate.
    unsafe { (PARAMS as *const u32).read_volatile() }
}

/// Whether the stub was the last thing to touch the record.
pub fn ran() -> bool {
    // SAFETY: as above.
    let word = unsafe { ((PARAMS + 4) as *const u32).read_volatile() };
    word == STUB_MAGIC
}

/// The value the stub writes next to the wake count.
const STUB_MAGIC: u32 = 0x5354_5542;
/// `PMU_EXT_LDO_P1_0P1A.XPD`: the in-package PSRAM's supply.
const PSRAM_RAIL_XPD: u32 = 1 << 8;
