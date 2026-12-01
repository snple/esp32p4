//! Machine-mode interrupt control, the CLIC and interrupt dispatch.
//!
//! The ESP32-P4 has no PLIC; it uses an Espressif CLIC instead (TRM chapter 1),
//! with a memory-mapped control array. Each interrupt source owns one **word**,
//! but its fields are single bytes inside it:
//!
//! ```text
//!   0x2080_0000  mcliccfg     [3:1] MNLBITS: how many CTL bits encode the level
//!   0x2080_0004  clicinfo     NUM_INTERRUPTS = 48, CLICINTCTLBITS = 4
//!   0x2080_0008  mthreshold   `mintthresh` mirror; writes are ignored here
//!
//!   0x2080_1000 + 4*i + 0   clicintip[i]    pending
//!   0x2080_1000 + 4*i + 1   clicintie[i]    enable
//!   0x2080_1000 + 4*i + 2   clicintattr[i]  [2:1] TRIG, [0] SHV
//!   0x2080_1000 + 4*i + 3   clicintctl[i]   level in the high bits, priority below
//! ```
//!
//! Interrupt ids 0..15 belong to the CLINT (software and timer interrupts); the
//! 32 lines the peripheral interrupt matrix can drive start at id 16. When one
//! of them fires, `mcause` reads `0x8000_0000 | id`, so the CPU interrupt line
//! is `(mcause & 0xfff) - 16`.
//!
//! Handlers are plain `fn()`s kept in a table indexed by CPU interrupt line. The
//! trap entry runs with `MIE = 0`, so by default a handler is never preempted by
//! another interrupt on this core. A line can opt into preemption with
//! [`set_preemptible`]; the dispatcher then re-enables `MIE` around that
//! handler, and the CLIC lets a *higher* level run over it.
//!
//! # Levels
//!
//! `mcliccfg.MNLBITS` is set to 3, so `clicintctl[i]` programs an 8-bit level
//! byte: the three high bits are the level (0..=7) and the five low bits are
//! hardwired to 1. Level 0 therefore reads as `0x1f`, level 7 as `0xff`.
//!
//! The hardware compares that byte with `max(mintthresh.TH, mintstatus.MIL)`
//! and takes the interrupt only when the byte is *greater*. Two effects follow:
//!
//! - Of the interrupts pending at the same time, the highest level is served
//!   first. This needs no software support.
//! - A handler that re-enables `MIE` is preempted by levels above its own,
//!   because the hardware sets `MIL` to that handler's level on trap entry and
//!   restores it on `mret`. Equal and lower levels therefore wait, which is what
//!   makes [`set_preemptible`] safe to use on a handler that touches global
//!   state.
//!
//! # `mintthresh` and `mintstatus` CSRs
//!
//! [`set_threshold`] reaches the threshold through the `mintthresh` CSR, because
//! the mirror at `CLIC + 0x8` ignores writes on this implementation. The CSR
//! itself only exists from die revision 3.0 on: on v1.3 both it and `mintstatus`
//! raise an illegal instruction, so the HAL's wrapper checks the eFuse revision
//! before touching it. Everything else in this module stays away from those two
//! CSRs — `MIL` is maintained by the hardware for its own preemption decision,
//! and the "inside a handler" state that `mintstatus.MIL` would report is
//! tracked in software instead (see [`in_interrupt`]).

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};

use crate::register::mstatus;

/// Base of the CLIC's own configuration registers.
const CLIC_CONFIG: usize = 0x2080_0000;
/// Base of the per-interrupt byte fields.
const CLIC_INTS: usize = 0x2080_1000;

/// First CLIC id that belongs to a CPU interrupt line.
///
/// Lower ids are the CLINT's software and timer interrupts.
pub const FIRST_EXT_INTR_ID: u32 = 16;

/// CLIC id of the machine software interrupt (`msip` in the CLINT).
pub const MACHINE_SOFTWARE_ID: u32 = 3;

/// CLIC id of the machine timer interrupt (`mtimecmp` in the CLINT).
pub const MACHINE_TIMER_ID: u32 = 7;

/// Number of CPU interrupt lines the interrupt matrix can drive.
pub const CPU_INTERRUPT_COUNT: u32 = 32;

/// Level bits used by the CTL byte, matching the `mclicfg.MNLBITS` value set in
/// [`init`]. With three bits every level field is significant and the remaining
/// five bits of the byte are hardwired to 1.
const MNLBITS: u32 = 3;

/// Highest level `set_level` accepts (`MNLBITS = 3`).
pub const MAX_LEVEL: u8 = 7;

/// Low bits of the level byte: hardwired to 1 in hardware.
const LEVEL_BYTE_BASE: u8 = 0x1f;

/// Encode a level (0..=7) as the byte the hardware compares.
#[inline]
pub const fn level_byte(level: u8) -> u8 {
    ((level & MAX_LEVEL) << 5) | LEVEL_BYTE_BASE
}

/// The level encoded in a `clicintctl` byte.
///
/// `#[inline(always)]`, like the helpers below: [`dispatch`] runs from `.trap`
/// in RAM and must not call into flash, which an out-of-line copy would.
#[inline(always)]
pub const fn level_of_byte(byte: u8) -> u8 {
    (byte >> 5) & MAX_LEVEL
}

/// Program the machine interrupt threshold from `level`.
///
/// The CLIC takes a pending interrupt only when its level is above
/// `max(mintthresh.TH, mintstatus.MIL)`, so a threshold of level N holds off
/// everything at N and below while the levels above it keep running. This is the
/// level-aware substitute for disabling interrupts; level 0 — the reset value —
/// accepts every level.
///
/// Two hardware quirks, both measured on a v3.2 die: `TH` is the *low* byte of
/// the register (the reference manual puts it in the top byte, and the
/// memory-mapped mirror at `CLIC + 0x8` ignores writes), and it is encoded like a
/// `clicintctl` level byte. The register itself only exists from die revision 3.0
/// on; earlier cores raise an illegal instruction, which is why the HAL's
/// [`set_threshold`](crate::interrupt::set_threshold) wrapper checks the eFuse
/// revision first.
pub fn set_threshold(level: u8) {
    assert!(level <= MAX_LEVEL, "level out of range");
    // SAFETY: writing `mintthresh` only changes which levels may preempt.
    unsafe { core::arch::asm!("csrw 0x347, {}", in(reg) level_byte(level) as u32) };
}

/// The programmed threshold level.
#[inline]
pub fn threshold() -> u8 {
    let value: u32;
    // SAFETY: reading `mintthresh` has no side effects.
    unsafe { core::arch::asm!("csrr {}, 0x347", out(reg) value) };
    level_of_byte(value as u8)
}

/// Number of HP cores this runtime supports.
pub const CORES: usize = 2;

/// Handler per core and CPU interrupt line.
///
/// The CLIC and its 32 lines are per hart, so the same line number means
/// different things on core 0 and core 1: the table has to be indexed by hart
/// as well, or a line claimed on one core would run the other core's handler.
static HANDLERS: [[AtomicUsize; CPU_INTERRUPT_COUNT as usize]; CORES] =
    [const { [const { AtomicUsize::new(0) }; CPU_INTERRUPT_COUNT as usize] }; CORES];

/// CLIC ids whose handlers may be preempted, per core; bit index = CLIC id.
///
/// Two words because the ids run 3..=47 and 32-bit atomics are all this target
/// has.
static PREEMPTIBLE: [[AtomicU32; 2]; CORES] = [const { [const { AtomicU32::new(0) }; 2] }; CORES];

/// Let a handler of CLIC id `id` be preempted by a higher level.
///
/// [`dispatch`] re-enables `MIE` around such a handler and raises the threshold
/// to the handler's own level, so only interrupts above that level nest. Without
/// this, a handler runs to completion before any other interrupt on this core is
/// taken; that is the default for every line.
///
/// A preemptible handler shares the stack with the one it interrupted and can be
/// re-entered by nothing (equal and lower levels are held off), but it runs with
/// interrupts enabled, so shared state needs the same care as the main loop's.
pub fn set_preemptible(id: u32, enable: bool) {
    assert!(
        id < FIRST_EXT_INTR_ID + CPU_INTERRUPT_COUNT,
        "no such CLIC id"
    );
    let word = &PREEMPTIBLE[hart() as usize][(id / 32) as usize];
    let bit = 1 << (id % 32);
    if enable {
        word.fetch_or(bit, Ordering::AcqRel);
    } else {
        word.fetch_and(!bit, Ordering::AcqRel);
    }
}

/// Whether a handler of CLIC id `id` may be preempted by a higher level.
#[inline]
pub fn is_preemptible(id: u32) -> bool {
    id < FIRST_EXT_INTR_ID + CPU_INTERRUPT_COUNT
        && PREEMPTIBLE[hart() as usize][(id / 32) as usize].load(Ordering::Acquire)
            & (1 << (id % 32))
            != 0
}

/// Handler of the machine software interrupt, per core.
///
/// `msip` is a pending bit in the CLINT, core-local like the timer's comparator:
/// each core takes its own and clears it the same way.
static MACHINE_SOFTWARE: [AtomicUsize; CORES] = [const { AtomicUsize::new(0) }; CORES];

/// Base of this core's CLINT window.
const CLINT_BASE: usize = 0x2000_0000;
/// `msip` inside the CLINT.
const CLINT_MSIP: usize = 0x0000;
/// Offset of the *other* core's CLINT window (`CLINT_OTHER_CORE` in `esp32p4.yaml`).
const CLINT_OTHER_CORE_OFFSET: usize = 0x1_0000;

/// Handler of the machine timer interrupt, per core.
///
/// The CLINT is core-local like the CLIC, so each core arms its own comparator
/// and runs its own handler; only the counter behind it is shared.
static MACHINE_TIMER: [AtomicUsize; CORES] = [const { AtomicUsize::new(0) }; CORES];

/// Set while a registered handler runs, per core: what `mintstatus.MIL != 0`
/// reports on a controller that implements it.
static IN_HANDLER: [AtomicBool; CORES] = [const { AtomicBool::new(false) }; CORES];
/// Level of the handler that is running, or 0 outside a handler, per core.
static HANDLER_LEVEL: [AtomicU8; CORES] = [const { AtomicU8::new(0) }; CORES];

/// Bumped for every interrupt the trap entry dispatches on this core.
///
/// Per core, not global: a core that is parked waiting for its own timer must not
/// be woken by a count another core incremented, which is what happened when this
/// was one counter for the chip.
static LOCAL_EPOCH: [AtomicU32; CORES] = [const { AtomicU32::new(0) }; CORES];

/// Bumped for every interrupt the trap entry dispatches.
///
/// Lets a driver that parks the core tell "the timer I armed expired" from
/// "something else needed the CPU": [`epoch`] read before and after a `wfi`
/// differs in both cases, but only the first one is a reason to keep sleeping
/// past the deadline.
static IRQ_EPOCH: AtomicU32 = AtomicU32::new(0);

/// Number of interrupts dispatched so far.
///
/// The value wraps; only compare two readings with `!=`.
#[inline]
pub fn epoch() -> u32 {
    IRQ_EPOCH.load(Ordering::Acquire)
}

/// Number of interrupts dispatched on *this* core so far.
///
/// This is what a parked core compares against: an interrupt taken by the other
/// core says nothing about whether this one was woken.
#[inline]
pub fn local_epoch() -> u32 {
    LOCAL_EPOCH[hart() as usize].load(Ordering::Acquire)
}

/// Which core this code is running on.
///
/// `mhartid` is the hart's own id: 0 for HP core 0, 1 for HP core 1.
#[inline(always)]
pub fn hart() -> u32 {
    let hart: u32;
    // SAFETY: reading a read-only CSR has no side effects.
    unsafe { core::arch::asm!("csrr {hart}, mhartid", hart = out(reg) hart) };
    hart
}

/// Byte address of `clicintXX[id]` for `field` 0..=3, by CLIC id.
///
/// Every id — the CLINT's own software and timer interrupts as well as the 32
/// lines fed by the peripheral matrix — has its four bytes at the same place.
#[inline(always)]
fn id_byte(id: u32, field: usize) -> *mut u8 {
    (CLIC_INTS + id as usize * 4 + field) as *mut u8
}

/// Byte address of the CLIC word of CPU interrupt line `cpu_int`.
#[inline(always)]
fn int_byte(cpu_int: u32, field: usize) -> *mut u8 {
    id_byte(cpu_int + FIRST_EXT_INTR_ID, field)
}

/// The CLIC level of id `id`, matrix line or CLINT interrupt alike.
///
/// `#[inline(always)]` for the same reason as [`level_of_byte`]: this runs from
/// the trap entry.
#[inline(always)]
fn level_of_id(id: u32) -> u8 {
    // SAFETY: fixed MMIO address.
    level_of_byte(unsafe { core::ptr::read_volatile(id_byte(id, 3)) })
}

/// Number of interrupt sources the CLIC reports.
///
/// A sanity check on the base address: this chip returns 48.
#[inline]
pub fn interrupt_count() -> u32 {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::read_volatile((CLIC_CONFIG + 0x4) as *const u32) & 0x1fff }
}

/// Configure the CLIC for direct (non-vectored) delivery.
///
/// Every interrupt then enters through the single trap entry, which dispatches
/// on `mcause` — no vector table in RAM.
///
/// Called once from `_start`.
///
/// This leaves the interrupt threshold at its reset value of 0, which accepts
/// every level; [`set_threshold`] is the way to raise it.
pub fn init() {
    // SAFETY: fixed MMIO addresses, and no interrupt is enabled yet.
    unsafe {
        let cfg = CLIC_CONFIG as *mut u32;
        let value = core::ptr::read_volatile(cfg);
        core::ptr::write_volatile(cfg, (value & !(0b111 << 1)) | (MNLBITS << 1));
    }
}

/// Disable machine interrupts and return the previous `MIE` state.
#[inline(always)]
pub fn disable() -> bool {
    let was_enabled = mstatus::mie();
    mstatus::clear_mie();
    was_enabled
}

/// Enable machine interrupts.
///
/// # Safety
///
/// The trap handler and every unmasked interrupt source must be ready to run.
#[inline(always)]
pub unsafe fn enable() {
    unsafe { mstatus::set_mie() }
}

/// Restore the `MIE` state returned by [`disable`].
///
/// # Safety
///
/// Must be called with the same nesting discipline as [`disable`].
#[inline(always)]
pub unsafe fn restore(was_enabled: bool) {
    if was_enabled {
        unsafe { enable() }
    }
}

/// Returns whether machine interrupts are currently enabled.
#[inline(always)]
pub fn is_enabled() -> bool {
    mstatus::mie()
}

/// Run `f` with machine interrupts disabled.
#[inline(always)]
pub fn free<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    let was_enabled = disable();
    let result = f();
    unsafe { restore(was_enabled) };
    result
}

/// Register the handler for CPU interrupt line `cpu_int`.
///
/// Call [`unmask`] afterwards, and [`enable`] once, to actually take the
/// interrupt.
pub fn set_handler(cpu_int: u32, handler: fn()) {
    let core = hart() as usize;
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    HANDLERS[core][cpu_int as usize].store(handler as usize, Ordering::Release);
}

/// Remove the handler of CPU interrupt line `cpu_int`.
///
/// The line keeps its CLIC configuration; a spurious interrupt dispatches to
/// nothing. Mask the line first with [`mask`].
pub fn clear_handler(cpu_int: u32) {
    let core = hart() as usize;
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    HANDLERS[core][cpu_int as usize].store(0, Ordering::Release);
}

/// Unmask CPU interrupt line `cpu_int`.
///
/// The line is level-triggered and not hardware-vectored, so it enters through
/// the common trap entry. Its level is whatever [`set_level`] programmed
/// (level 0 after reset).
///
/// # Safety
///
/// A handler must be registered for this line, and firing it immediately must be
/// safe — that is, the peripheral's interrupt source is either idle or already
/// routed to this line.
pub unsafe fn unmask(cpu_int: u32) {
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");

    // SAFETY: fixed MMIO addresses; the caller vouched for the consequences.
    unsafe {
        // `clicintattr`: MODE (bits 7:6) is hardwired to machine mode
        // (`mcliccfg.NMBITS = 0`), but it is written explicitly to keep the
        // byte at its documented value; `TRIG = 0b00` selects a positive level
        // and `SHV = 0` the shared, non-vectored trap entry.
        core::ptr::write_volatile(int_byte(cpu_int, 2), 0b11 << 6);
        core::ptr::write_volatile(int_byte(cpu_int, 1), 1);
    }
}

/// Program the CLIC level of CPU interrupt line `cpu_int`.
///
/// Levels order interrupts that are pending at the same time; a higher level is
/// taken first. They do not cause nesting, because the trap entry runs with
/// `MIE = 0` (see the module documentation).
///
/// Must be called before [`unmask`] to take effect on the first interrupt.
pub fn set_level(cpu_int: u32, level: u8) {
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    assert!(level <= MAX_LEVEL, "level out of range");
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(int_byte(cpu_int, 3), level_byte(level)) };
}

/// The CLIC level programmed for `cpu_int`.
#[inline(always)]
pub fn level(cpu_int: u32) -> u8 {
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    // SAFETY: fixed MMIO address.
    let byte = unsafe { core::ptr::read_volatile(int_byte(cpu_int, 3)) };
    level_of_byte(byte)
}

/// Set the CLIC pending bit of `cpu_int`.
///
/// The runtime configures lines as level-triggered, so the bit follows the
/// source: a write only sticks while the source is asserting. Useful to
/// re-trigger a line whose source is still active.
pub fn pend(cpu_int: u32) {
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(int_byte(cpu_int, 0), 1) };
}

/// Clear the CLIC pending bit of `cpu_int`.
///
/// A level-triggered source that is still asserting sets it again immediately.
pub fn unpend(cpu_int: u32) {
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(int_byte(cpu_int, 0), 0) };
}

/// Mask CPU interrupt line `cpu_int`.
pub fn mask(cpu_int: u32) {
    assert!(cpu_int < CPU_INTERRUPT_COUNT, "no such CPU interrupt line");
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(int_byte(cpu_int, 1), 0) };
}

/// Install the handler for this core's machine timer interrupt.
///
/// The machine timer is the CLINT's own comparator, not a peripheral: it has no
/// entry in the interrupt matrix, so it is claimed here rather than through the
/// line machinery.
pub fn set_machine_timer_handler(handler: fn()) {
    MACHINE_TIMER[hart() as usize].store(handler as usize, Ordering::Release);
}

/// Remove this core's machine timer handler.
pub fn clear_machine_timer_handler() {
    MACHINE_TIMER[hart() as usize].store(0, Ordering::Release);
}

/// Install the handler for this core's machine software interrupt.
///
/// `msip` is the CLINT's own pending bit, not a peripheral, so it is claimed
/// here rather than through the line machinery. The dispatch clears the bit
/// before calling the handler, so a handler that returns without acknowledging
/// cannot re-enter itself.
pub fn set_machine_software_handler(handler: fn()) {
    MACHINE_SOFTWARE[hart() as usize].store(handler as usize, Ordering::Release);
}

/// Remove this core's machine software interrupt handler.
pub fn clear_machine_software_handler() {
    MACHINE_SOFTWARE[hart() as usize].store(0, Ordering::Release);
}

/// Raise the machine software interrupt of `core`.
///
/// Writing this core's own window pends it here; the other core's window is
/// reachable at [`CLINT_OTHER_CORE_OFFSET`], which is how one core pokes the
/// other without going through the interrupt matrix.
///
/// `msip` is a single pending bit, not a counter: raises that arrive before the
/// target has run its handler collapse into one interrupt. Treat it as "there is
/// something to look at", and keep that something in a place that does not
/// collapse — the HAL's `multicore::Queue`, a counter, a flag.
pub fn raise_machine_software(core: u32) {
    let base = if core == hart() {
        CLINT_BASE
    } else {
        CLINT_BASE + CLINT_OTHER_CORE_OFFSET
    };
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile((base + CLINT_MSIP) as *mut u32, 1) };
}

/// Clear this core's machine software interrupt request.
pub fn clear_machine_software() {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile((CLINT_BASE + CLINT_MSIP) as *mut u32, 0) };
}

/// Whether this core's machine software interrupt is pending.
pub fn machine_software_pending() -> bool {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::read_volatile((CLINT_BASE + CLINT_MSIP) as *const u32) & 1 != 0 }
}

/// Program the CLIC level of this core's machine software interrupt.
pub fn set_machine_software_level(level: u8) {
    assert!(level <= MAX_LEVEL, "level out of range");
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(id_byte(MACHINE_SOFTWARE_ID, 3), level_byte(level)) };
}

/// Unmask this core's machine software interrupt.
///
/// Configured like the machine timer, i.e. positive level-triggered
/// (`clicintattr.TRIG = 0`, bits `[2:1]`). That is the right shape for `msip`:
/// the CLIC's pending bit follows the CLINT bit, so clearing `msip` in the
/// handler is what acknowledges the interrupt. An edge configuration would make
/// the pending bit latched and read/write instead, and a source that stays
/// asserted would have to be un-pended by hand.
pub fn unmask_machine_software() {
    // SAFETY: fixed MMIO addresses. `0b11 << 6` is machine mode with `TRIG = 0`,
    // which the reference manual defines as positive level-triggered.
    unsafe {
        core::ptr::write_volatile(id_byte(MACHINE_SOFTWARE_ID, 2), 0b11 << 6);
        core::ptr::write_volatile(id_byte(MACHINE_SOFTWARE_ID, 1), 1);
    }
}

/// Mask this core's machine software interrupt.
pub fn mask_machine_software() {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(id_byte(MACHINE_SOFTWARE_ID, 1), 0) };
}

/// Program the CLIC level of this core's machine timer interrupt.
pub fn set_machine_timer_level(level: u8) {
    assert!(level <= MAX_LEVEL, "level out of range");
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(id_byte(MACHINE_TIMER_ID, 3), level_byte(level)) };
}

/// Unmask this core's machine timer interrupt.
///
/// The interrupt stays pending while the counter is at or past `mtimecmp`, so
/// the handler acknowledges it by moving the comparator, not by clearing a flag.
pub fn unmask_machine_timer() {
    // SAFETY: fixed MMIO addresses. The attribute byte is set the same way the
    // line machinery does it: machine mode, level-triggered, shared entry.
    unsafe {
        core::ptr::write_volatile(id_byte(MACHINE_TIMER_ID, 2), 0b11 << 6);
        core::ptr::write_volatile(id_byte(MACHINE_TIMER_ID, 1), 1);
    }
}

/// Mask this core's machine timer interrupt.
pub fn mask_machine_timer() {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::write_volatile(id_byte(MACHINE_TIMER_ID, 1), 0) };
}

/// Whether this core's machine timer interrupt is pending.
///
/// It stays pending while the counter is at or past the comparator, so a handler
/// that does not move the comparator leaves the core in the interrupt.
pub fn machine_timer_pending() -> bool {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::read_volatile(id_byte(MACHINE_TIMER_ID, 0)) & 1 != 0 }
}

/// Whether this core's machine timer interrupt is unmasked.
pub fn machine_timer_unmasked() -> bool {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::read_volatile(id_byte(MACHINE_TIMER_ID, 1)) & 1 != 0 }
}

/// Returns whether `cpu_int` is currently unmasked.
#[inline]
pub fn is_unmasked(cpu_int: u32) -> bool {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::read_volatile(int_byte(cpu_int, 1)) & 1 != 0 }
}

/// Returns whether `cpu_int` is pending in the CLIC.
#[inline]
pub fn is_pending(cpu_int: u32) -> bool {
    // SAFETY: fixed MMIO address.
    unsafe { core::ptr::read_volatile(int_byte(cpu_int, 0)) & 1 != 0 }
}

/// Run the handler registered for the CLIC id in `mcause`.
///
/// Called from the trap entry, which runs with interrupts already disabled.
///
/// The id is the CLIC's own: 3 is the machine software interrupt, 7 the machine
/// timer, and 16..=47 are the CPU interrupt lines the peripheral matrix drives.
///
/// Placed in `.trap` (RAM) together with the trap entry: the dispatch itself
/// must not depend on the flash cache, so that a `#[ramfunc]` handler can be
/// reached while it is suspended. Only what the handler itself calls needs the
/// same treatment.
#[unsafe(link_section = ".trap")]
pub(crate) fn dispatch(id: u32) {
    IRQ_EPOCH.fetch_add(1, Ordering::Release);
    LOCAL_EPOCH[hart() as usize].fetch_add(1, Ordering::Release);

    let core = hart() as usize;

    // `msip` is a pending bit and the source is level-triggered, so clearing the
    // CLINT bit is the only acknowledgement needed and it has to happen before
    // the handler runs: a handler that returned without clearing would be
    // entered again at once. The other sources are acknowledged by their
    // peripheral, inside the handler.
    if id == MACHINE_SOFTWARE_ID {
        // SAFETY: fixed MMIO address.
        unsafe { core::ptr::write_volatile((CLINT_BASE + CLINT_MSIP) as *mut u32, 0) };
    }

    let handler = match id {
        MACHINE_TIMER_ID => MACHINE_TIMER[core].load(Ordering::Acquire),
        MACHINE_SOFTWARE_ID => MACHINE_SOFTWARE[core].load(Ordering::Acquire),
        id if id < FIRST_EXT_INTR_ID => return,
        id if id < FIRST_EXT_INTR_ID + CPU_INTERRUPT_COUNT => {
            HANDLERS[core][(id - FIRST_EXT_INTR_ID) as usize].load(Ordering::Acquire)
        }
        _ => return,
    };
    if handler == 0 {
        return;
    }

    let previous_in_handler = IN_HANDLER[core].swap(true, Ordering::Relaxed);
    let previous_level = HANDLER_LEVEL[core].swap(level_of_id(id), Ordering::Relaxed);

    // Preemptible line: re-enable interrupts so a higher level can run over this
    // handler. Nothing needs to be programmed for that — the hardware keeps
    // `mintstatus.MIL` at the level of the handler it just entered, and the
    // effective threshold is `max(MIL, TH)`, so equal and lower levels stay
    // pending until this one returns.
    let preemptible = is_preemptible(id);
    if preemptible {
        // SAFETY: the handler is installed, and the CLIC now lets only higher
        // levels through.
        unsafe { enable() };
    }

    // SAFETY: `set_handler`, `set_machine_timer_handler` and
    // `set_machine_software_handler` only ever store a `fn()`.
    let handler: fn() = unsafe { core::mem::transmute(handler) };
    handler();

    if preemptible {
        // `mret` restores `MIE` from `MPIE`, which the trap entry saved, so
        // masking here cannot leak into the interrupted code.
        mstatus::clear_mie();
    }

    HANDLER_LEVEL[core].store(previous_level, Ordering::Relaxed);
    IN_HANDLER[core].store(previous_in_handler, Ordering::Relaxed);
}

/// Decode `mcause` into `(is_interrupt, code)`.
///
/// `#[inline(always)]` keeps this inside `_start_trap_rust`, which runs from
/// RAM: an out-of-line copy would live in `.text` and add a flash fetch to the
/// trap path.
#[inline(always)]
pub(crate) fn decode_cause(cause: usize) -> (bool, usize) {
    (cause & (1 << 31) != 0, cause & 0x0fff)
}

/// Whether the core is currently executing an interrupt handler.
///
/// Tracked by [`dispatch`] rather than read from `mintstatus`, which is not
/// available on every die revision (see the module documentation).
#[inline]
pub fn in_interrupt() -> bool {
    IN_HANDLER[hart() as usize].load(Ordering::Relaxed)
}

/// The CLIC level of the handler being executed, or 0 outside a handler.
#[inline]
pub fn current_level() -> u8 {
    HANDLER_LEVEL[hart() as usize].load(Ordering::Relaxed)
}

/// Stop the core until an interrupt is pending.
///
/// `wfi` also wakes for an unmasked interrupt that is held off by a raised
/// threshold, so it doubles as the sleep primitive of a poll loop.
#[inline]
pub fn sleep() {
    // SAFETY: `wfi` only parks the core until an interrupt is pending.
    unsafe { core::arch::asm!("wfi", options(nomem, nostack)) }
}
