//! Interrupts: CPU lines, the peripheral matrix, handler ownership and levels.
//!
//! ```text
//!   peripheral IRQ ──► interrupt matrix ──► CPU line 0..31 ──► CLIC ──► core
//!   (e.g. SYSTIMER)     INTERRUPT_CORE0      (one of 32)       (level,
//!                       128 sources                            enable,
//!                                                              pending)
//! ```
//!
//! The chip has 128 peripheral interrupt sources but only 32 CPU interrupt
//! lines, so the matrix maps each source onto a line. Several sources may share
//! a line; a handler then decides which one fired with [`source_pending`]. The
//! CLIC adds a level, an enable bit and a pending bit per line ([`Level`]), and
//! the trap entry dispatches to the handler registered for the line.
//!
//! # Two levels of API
//!
//! - [`claim`] is the normal way to take a line: it checks that nobody else owns
//!   it, routes the source, programs the level, installs the handler and returns
//!   an [`InterruptHandler`] that masks the line and gives the ownership back on
//!   drop.
//! - The raw functions re-exported from `esp32p4-rt` ([`set_handler`],
//!   [`unmask`], [`mask`], …) remain available for the rare case where the line
//!   lifetime is not lexical.
//!
//! Lines the HAL itself drives:
//!
//! | Line | Owner |
//! |------|-------|
//! | 19 | `SYSTIMER` target 0, used by [`Delay::sleep_us`](crate::delay::Delay::sleep_us) |
//! | 20 | Ethernet MAC |
//!
//! Drivers that cannot know the line at compile time take it as an argument
//! instead:
//! [`TimerGroup0::enable_timer0_interrupt`](crate::timer::TimerGroup0::enable_timer0_interrupt)
//! and [`Systimer::enable_alarm1_interrupt`](crate::systimer::Systimer::enable_alarm1_interrupt)
//! claim whatever line the application passes, so the general-purpose timers
//! and the system timer alarms can share the lines nobody else wanted.
//!
//! # Levels
//!
//! `mcliccfg.MNLBITS` is 3, so each line has an 8-bit level byte: three level
//! bits and five low bits hardwired to 1 (level 0 reads as `0x1f`, level 7 as
//! `0xff`). The hardware compares that byte against
//! `max(mintthresh.TH, mintstatus.MIL)` and takes the interrupt only when the
//! byte is greater.
//!
//! Two things follow, and they are all the "priority" this chip offers:
//!
//! - Of several interrupts pending at the same time, the highest level runs
//!   first. This costs nothing to use — set the level when claiming the line.
//! - A handler can be *preempted* by a higher level, but only after it opts in
//!   with [`InterruptHandler::enable_preemption`]: the trap entry runs with
//!   `MIE = 0`, so without that a handler always runs to completion. With it, the
//!   dispatcher re-enables interrupts and pins the threshold at the handler's own
//!   level, so equal and lower levels wait for it to return.
//!
//! [`set_threshold`] with [`with_threshold`] is the third piece: it holds off
//! everything at a level and below while leaving the levels above it running,
//! which is a cheaper guard than a full critical section.
//!
//! # Handler rules
//!
//! - Clear the peripheral's status before returning, otherwise a level-triggered
//!   source re-fires immediately.
//! - Do not block: [`sleep`] would park the core inside the handler.
//! - Shared state with the main loop needs [`free`]/[`Mutex`] or atomics. A
//!   preemptible handler shares state with the handlers above it too, so treat it
//!   like the main loop: no references that outlive their critical section.
//!
//! # Example
//!
//! ```ignore
//! use esp32p4_hal::interrupt::{self, CpuInterrupt, Interrupt, Level};
//!
//! fn timer_isr() {
//!     // acknowledge the peripheral here
//! }
//!
//! // Take line 21 for the timer, at level 2, and start taking it.
//! let handler = unsafe {
//!     interrupt::claim(Interrupt::TG0_T0, CpuInterrupt::new(21), Level::new(2), timer_isr)
//! };
//! // Let level 3 and above run over this handler.
//! handler.enable_preemption();
//! handler.enable();
//! unsafe { interrupt::enable() };
//! ```
//!
//! Sharing a line:
//!
//! ```ignore
//! fn shared_isr() {
//!     if interrupt::source_pending(Interrupt::LP_GPIO) {
//!         // handle the GPIO source
//!     }
//!     if interrupt::source_pending(Interrupt::RMT) {
//!         // handle RMT
//!     }
//! }
//!
//! let handler = unsafe {
//!     interrupt::claim(Interrupt::LP_GPIO, CpuInterrupt::new(22), Level::LOW, shared_isr)
//! };
//! interrupt::route(Interrupt::RMT, CpuInterrupt::new(22)); // second source
//! ```

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, Ordering};

use esp32p4_pac::interrupt_core0::BASE as MATRIX_CORE0;
use esp32p4_pac::interrupt_core1::BASE as MATRIX_CORE1;
use esp32p4_rt::interrupt as rt;

/// A peripheral interrupt source, i.e. one input of the interrupt matrix.
pub use esp32p4_pac::Interrupt;

pub use esp32p4_rt::interrupt::{
    CORES, CPU_INTERRUPT_COUNT, MACHINE_SOFTWARE_ID, MACHINE_TIMER_ID, MAX_LEVEL, clear_handler,
    current_level, disable, enable, epoch, hart, in_interrupt, is_enabled, is_pending,
    is_preemptible, is_unmasked, level, local_epoch, mask, pend, restore, set_handler, set_level,
    set_preemptible, sleep, unmask, unpend,
};
pub use esp32p4_rt::interrupt::{
    clear_machine_software, clear_machine_software_handler, machine_software_pending,
    mask_machine_software, raise_machine_software, set_machine_software_handler,
    set_machine_software_level, unmask_machine_software,
};
pub use esp32p4_rt::interrupt::{
    clear_machine_timer_handler, machine_timer_pending, machine_timer_unmasked, mask_machine_timer,
    set_machine_timer_handler, set_machine_timer_level, unmask_machine_timer,
};

/// Number of interrupt sources the matrix accepts.
pub const SOURCE_COUNT: u32 = 128;

/// One input of the interrupt matrix.
///
/// The register map only names 95 of the 128 sources (the Ethernet MAC's, for
/// example, is missing), so the routing API takes this type rather than the
/// [`Interrupt`] enum: every named source converts into it with `From`, and the
/// gaps are available as constants or through [`Source::new`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Source(u8);

impl Source {
    /// The source with matrix index `id` (0..=127).
    ///
    /// TRM Table 13.4-1 lists the index of every source; it is also the offset
    /// of the source's map register divided by four.
    pub const fn new(id: u8) -> Self {
        assert!(id < SOURCE_COUNT as u8, "no such interrupt source");
        Self(id)
    }

    /// The matrix index, which is also the offset of its map register divided
    /// by four.
    #[inline]
    pub const fn id(self) -> u8 {
        self.0
    }

    /// Ethernet MAC (`SBD_INTR`), matrix index 92.
    ///
    /// The MAC declares no interrupt in the register map, so there is no
    /// `Interrupt` variant for it.
    pub const SBD: Self = Self(92);
}

impl From<Interrupt> for Source {
    #[inline]
    fn from(source: Interrupt) -> Self {
        Self(source.number() as u8)
    }
}

/// Offset of `COREx_INTR_STATUS_REG_0` in the matrix.
const INTR_STATUS: u32 = 0x0200;

/// Base of the interrupt matrix of `core`.
///
/// Each HP core has its own matrix at the same layout: a source may be routed to
/// different lines on the two cores, and the status registers are per core too.
#[inline]
fn matrix_base(core: u32) -> u32 {
    match core {
        0 => MATRIX_CORE0,
        _ => MATRIX_CORE1,
    }
}

/// A CPU interrupt line.
///
/// The value is the line number the matrix maps a source to, not a CLIC id:
/// CLIC ids 16..=47 correspond to lines 0..=31.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct CpuInterrupt(u8);

impl CpuInterrupt {
    /// The line with number `line` (0..=31).
    pub const fn new(line: u8) -> Self {
        assert!(
            line < CPU_INTERRUPT_COUNT as u8,
            "no such CPU interrupt line"
        );
        Self(line)
    }

    /// The line number.
    #[inline]
    pub const fn number(self) -> u8 {
        self.0
    }

    /// The line as a mask bit, for a set of lines.
    #[inline]
    pub const fn bit(self) -> u32 {
        1 << self.0
    }
}

impl From<CpuInterrupt> for u32 {
    #[inline]
    fn from(line: CpuInterrupt) -> Self {
        line.0 as u32
    }
}

/// CPU interrupt lines claimed by this HAL.
pub mod lines {
    use super::CpuInterrupt;

    /// `SYSTIMER` target 0 comparator, used for timed sleeps.
    pub const SYSTIMER_TARGET0: CpuInterrupt = CpuInterrupt::new(19);
    /// Ethernet MAC (`ETH_MAC_INTR`, delivered as `SBD_INTR`).
    pub const EMAC: CpuInterrupt = CpuInterrupt::new(20);
}

/// A CLIC interrupt level.
///
/// Level 0 is the reset default and the lowest; level 7 is the highest. The
/// three bits live in the top of the 8-bit `clicintctl` byte, whose low five
/// bits are hardwired to 1 — [`byte`](Self::byte) returns the full byte the
/// hardware compares.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Level(u8);

impl Level {
    /// Level 0, the reset default.
    pub const LOW: Self = Self(0);
    /// Level 7, the highest.
    pub const HIGH: Self = Self(MAX_LEVEL);

    /// The level with number `level` (0..=7).
    pub const fn new(level: u8) -> Self {
        assert!(level <= MAX_LEVEL, "level out of range");
        Self(level)
    }

    /// The level number.
    #[inline]
    pub const fn number(self) -> u8 {
        self.0
    }

    /// The `clicintctl` byte for this level.
    #[inline]
    pub const fn byte(self) -> u8 {
        rt::level_byte(self.0)
    }

    /// Decode a `clicintctl` byte.
    #[inline]
    pub const fn from_byte(byte: u8) -> Self {
        Self(rt::level_of_byte(byte))
    }
}

impl Default for Level {
    fn default() -> Self {
        Self::LOW
    }
}

// ============================================================================
// Threshold
// ============================================================================

/// Hold off every interrupt at `level` or below.
///
/// This is the level-aware alternative to a critical section: lines above
/// `level` still interrupt, so a short piece of main-loop code can protect itself
/// from the ordinary traffic without delaying the urgent handler. Level 0 — the
/// reset value — accepts everything.
///
/// Only the *main loop* is affected in practice: a handler that is not
/// preemptible already runs with interrupts masked, and a preemptible one is
/// protected by the hardware's own `mintstatus.MIL`.
///
/// The CLIC threshold register only exists from die revision 3.0 on, so this does
/// nothing on older cores — see [`threshold_supported`].
pub fn set_threshold(level: Level) {
    if threshold_supported() {
        rt::set_threshold(level.number());
    }
}

/// The level currently held off, level 0 meaning "nothing held off".
#[inline]
pub fn threshold() -> Level {
    if threshold_supported() {
        Level::new(rt::threshold())
    } else {
        Level::LOW
    }
}

/// Whether this die has a CLIC threshold register.
///
/// Measured: present on v3.2, an illegal instruction on v1.3 (which is also why
/// the register is only reachable as a CSR — the memory-mapped mirror next to
/// `mcliccfg` ignores writes).
#[inline]
pub fn threshold_supported() -> bool {
    crate::efuse::chip_version().revision() >= 300
}

/// Run `f` with the threshold raised to `level`, restoring the old one after.
///
/// Unlike [`free`], interrupts above `level` still run, so this hands out no
/// [`CriticalSection`] and cannot be used to reach a [`Mutex`].
pub fn with_threshold<R>(level: Level, f: impl FnOnce() -> R) -> R {
    let previous = threshold();
    set_threshold(level);
    let result = f();
    set_threshold(previous);
    result
}

// ============================================================================
// Interrupt matrix
// ============================================================================

/// Address of the matrix's map register for `source`.
///
/// The 128 map registers are consecutive, four bytes apart and in source order
/// (`CORE0_INTR_STATUS_REG_0` covers sources 0..=31, and so on), so the source
/// id doubles as the register index.
#[inline]
fn map_register(core: u32, source: Source) -> *mut u32 {
    (matrix_base(core) + 4 * source.id() as u32) as *mut u32
}

/// Map `source` onto CPU interrupt line `line`.
///
/// A source may be mapped onto exactly one line per core; mapping it again moves
/// it. Several sources may share a line. The source stays pending until its
/// peripheral is acknowledged, so route it before unmasking the line.
pub fn route(source: impl Into<Source>, line: CpuInterrupt) {
    // The register holds the destination as the **CLIC id**, not as the line
    // number: the 32 external interrupts sit at CLIC ids 16..=47, so a source
    // routed to the bare line number lands on a CLINT id and is never taken.
    // SAFETY: `Source` only holds indices below `SOURCE_COUNT`, and the block is
    // MMIO.
    unsafe {
        core::ptr::write_volatile(
            map_register(rt::hart(), source.into()),
            line.number() as u32 + rt::FIRST_EXT_INTR_ID,
        )
    };
}

/// The line `source` is currently mapped to.
///
/// Sources the bootloader left unmapped (or mapped below the CLIC's external
/// interrupt ids) report line 0.
pub fn route_of(source: impl Into<Source>) -> CpuInterrupt {
    // SAFETY: see `route`.
    let value = unsafe { core::ptr::read_volatile(map_register(rt::hart(), source.into())) };
    let id = (value & 0x3f).saturating_sub(rt::FIRST_EXT_INTR_ID);
    CpuInterrupt::new(id.min(CPU_INTERRUPT_COUNT - 1) as u8)
}

/// Whether `source` is currently asserting.
///
/// The matrix latches one status bit per source, so a handler for a shared line
/// can tell its sources apart without touching the peripherals.
#[inline]
pub fn source_pending(source: impl Into<Source>) -> bool {
    let id = source.into().id() as u32;
    // SAFETY: `INTR_STATUS` holds four registers covering all 128 sources.
    let status = unsafe {
        core::ptr::read_volatile(
            (matrix_base(rt::hart()) + INTR_STATUS + 4 * (id / 32)) as *const u32,
        )
    };
    status & (1 << (id % 32)) != 0
}

// ============================================================================
// Line ownership
// ============================================================================

/// Lines currently handed out by [`claim`], per core.
///
/// The 32 lines exist on each hart, so core 0 claiming line 21 says nothing
/// about core 1.
static CLAIMED: [AtomicU32; rt::CORES] = [const { AtomicU32::new(0) }; rt::CORES];

/// A CPU interrupt line taken by [`claim`].
///
/// Dropping it masks the line, removes the handler and gives the line back;
/// [`leak`](Self::leak) keeps it for the rest of the program, which is what
/// drivers whose line outlives their handle need.
pub struct InterruptHandler {
    line: CpuInterrupt,
}

impl InterruptHandler {
    /// The line this handler owns.
    #[inline]
    pub fn line(&self) -> CpuInterrupt {
        self.line
    }

    /// Unmask the line, so a pending source can be taken.
    pub fn enable(&self) {
        // SAFETY: `claim` installed the handler for this line.
        unsafe { rt::unmask(self.line.number() as u32) };
    }

    /// Mask the line, leaving a pending request latched in the CLIC.
    pub fn disable(&self) {
        rt::mask(self.line.number() as u32);
    }

    /// Whether the line is unmasked.
    #[inline]
    pub fn is_enabled(&self) -> bool {
        rt::is_unmasked(self.line.number() as u32)
    }

    /// Let an interrupt of a higher level preempt this line's handler.
    ///
    /// Until this is called the handler runs to completion with interrupts
    /// masked, which is what every driver here relies on. Afterwards the handler
    /// runs with interrupts enabled and the threshold pinned to its own level, so
    /// only levels *above* it nest — equal and lower ones wait, and the handler
    /// cannot re-enter itself.
    ///
    /// A preemptible handler shares the stack with whatever it interrupted and
    /// may itself be interrupted anywhere, so:
    ///
    /// - keep it short, and take [`free`]/[`Mutex`] around shared state the way
    ///   the main loop does;
    /// - do not call blocking helpers: [`sleep`] and
    ///   [`Delay::sleep_us`](crate::delay::Delay::sleep_us) park the core, and
    ///   [`Mutex::borrow`] hands out a reference that outlives its section.
    ///
    /// Preemption is a per-core property like the CLIC itself: enabling it on
    /// core 0 does not touch core 1's line of the same number.
    pub fn enable_preemption(&self) {
        rt::set_preemptible(self.line.number() as u32 + rt::FIRST_EXT_INTR_ID, true);
    }

    /// Go back to running this line's handler with interrupts masked.
    pub fn disable_preemption(&self) {
        rt::set_preemptible(self.line.number() as u32 + rt::FIRST_EXT_INTR_ID, false);
    }

    /// Whether this line's handler may be preempted by a higher level.
    #[inline]
    pub fn preemption_enabled(&self) -> bool {
        rt::is_preemptible(self.line.number() as u32 + rt::FIRST_EXT_INTR_ID)
    }

    /// Keep the handler installed for the rest of the program.
    pub fn leak(self) {
        core::mem::forget(self);
    }
}

impl Drop for InterruptHandler {
    fn drop(&mut self) {
        let line = self.line.number() as u32;
        rt::mask(line);
        rt::clear_handler(line);
        rt::set_preemptible(line + rt::FIRST_EXT_INTR_ID, false);
        CLAIMED[rt::hart() as usize].fetch_and(!self.line.bit(), Ordering::AcqRel);
    }
}

impl core::fmt::Debug for InterruptHandler {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("InterruptHandler")
            .field("line", &self.line)
            .field("enabled", &self.is_enabled())
            .field("preemptible", &self.preemption_enabled())
            .finish()
    }
}

/// Take CPU interrupt line `line` for `source` and install `handler`.
///
/// The line is routed to `handler`, its level is programmed and the handler is
/// registered, but the line is left **masked**: call
/// [`InterruptHandler::enable`] once the peripheral is ready to interrupt (its
/// status acknowledged, its error sources unmasked).
///
/// # Panics
///
/// Panics when another [`claim`] still owns the line, which catches two drivers
/// silently overwriting each other's handler.
///
/// # Safety
///
/// The caller must ensure the source cannot be pending in a way that makes the
/// first interrupt unsafe — normally by acknowledging the peripheral before
/// enabling the line. The handler must clear its peripheral's status.
pub unsafe fn claim(
    source: impl Into<Source>,
    line: CpuInterrupt,
    level: Level,
    handler: fn(),
) -> InterruptHandler {
    let bit = line.bit();
    let claimed_by_core = &CLAIMED[rt::hart() as usize];
    let mut claimed = claimed_by_core.load(Ordering::Relaxed);
    loop {
        assert!(
            claimed & bit == 0,
            "CPU interrupt line {} is already in use",
            line.number()
        );
        match claimed_by_core.compare_exchange_weak(
            claimed,
            claimed | bit,
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => claimed = actual,
        }
    }

    route(source, line);
    rt::set_level(line.number() as u32, level.number());
    rt::set_handler(line.number() as u32, handler);
    // A line handed out again starts non-preemptible even if its previous owner
    // opted in: preemption is a property of the handler, not of the line.
    rt::set_preemptible(line.number() as u32 + rt::FIRST_EXT_INTR_ID, false);
    // Drop a request left over from before the claim; if the source is still
    // asserting, the level-triggered CLIC sets it again right away.
    rt::unpend(line.number() as u32);

    InterruptHandler { line }
}

// ============================================================================
// Critical sections
// ============================================================================

/// Proof that machine interrupts are disabled.
///
/// Handed to the closure of [`free`]; guards such as [`Mutex`] require it, so
/// shared state can only be touched inside a critical section.
#[derive(Clone, Copy)]
pub struct CriticalSection {
    _marker: core::marker::PhantomData<*const ()>,
}

impl CriticalSection {
    #[inline(always)]
    const fn new() -> Self {
        Self {
            _marker: core::marker::PhantomData,
        }
    }
}

/// Run `f` with machine interrupts disabled, restoring the previous state after.
///
/// The closure receives a [`CriticalSection`] token that [`Mutex`] requires.
/// Sections nest: the outermost one decides when interrupts come back.
///
/// Keep them short — a critical section delays every interrupt, and the timer
/// used by [`sleep`] cannot wake the core until it ends.
#[inline]
pub fn free<F, R>(f: F) -> R
where
    F: FnOnce(CriticalSection) -> R,
{
    let was_enabled = rt::disable();
    let result = f(CriticalSection::new());
    // SAFETY: `was_enabled` is the state `disable` returned, and each `free`
    // restores exactly its own state.
    unsafe { rt::restore(was_enabled) };
    result
}

/// A value shared between an interrupt handler and the main loop.
///
/// Access requires a [`CriticalSection`] token, so it can only be reached with
/// interrupts disabled — which is what makes the `Sync` implementation sound on
/// a single core.
///
/// ```ignore
/// use core::cell::RefCell;
/// use esp32p4_hal::interrupt::{self, Mutex};
///
/// static QUEUE: Mutex<RefCell<Queue>> = Mutex::new(RefCell::new(Queue::new()));
///
/// interrupt::free(|cs| QUEUE.borrow(cs).borrow_mut().push(byte));
/// ```
pub struct Mutex<T> {
    data: UnsafeCell<T>,
}

// SAFETY: the only way to reach `data` is through a `CriticalSection` token,
// which proves that interrupts (and therefore any handler that could touch the
// value) are disabled on this single-core chip.
unsafe impl<T: Send> Sync for Mutex<T> {}

impl<T> Mutex<T> {
    /// Wrap `value`.
    pub const fn new(value: T) -> Self {
        Self {
            data: UnsafeCell::new(value),
        }
    }

    /// Borrow the value.
    ///
    /// The token proves interrupts are disabled. The reference is tied to the
    /// `Mutex`, not to the token, so it *can* outlive the critical section:
    /// copy the data out instead of returning the reference from [`free`] when
    /// the value has interior mutability that a handler also uses.
    #[inline]
    pub fn borrow(&self, _cs: CriticalSection) -> &T {
        // SAFETY: see the `Sync` implementation.
        unsafe { &*self.data.get() }
    }

    /// Raw pointer to the value, for handing it to code that cannot pass the
    /// token around.
    ///
    /// # Safety
    ///
    /// The caller must still guarantee that no interrupt handler touches the
    /// value concurrently.
    #[inline]
    pub fn as_ptr(&self) -> *mut T {
        self.data.get()
    }
}

/// One interrupt source's user handler, callable from that source's shim.
///
/// Every source gets its own slot, so registering one source's handler cannot
/// disturb another's, and each shim calls exactly one function it knows at
/// compile time — no table, no index, no function pointer smuggled through an
/// integer.
///
/// A driver keeps one `static` slot per interrupt source and calls
/// [`call`](Self::call) from the shim it installs with [`claim`].
pub(crate) struct HandlerSlot(Mutex<HandlerCell>);

/// The handler a slot holds: one `fn` or nothing.
type HandlerCell = core::cell::Cell<Option<fn()>>;

impl HandlerSlot {
    /// An empty slot, ready to be put in a `static`.
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(core::cell::Cell::new(None)))
    }

    /// Installs `handler`, replacing any previous one.
    pub(crate) fn set(&self, handler: fn()) {
        free(|cs| self.0.borrow(cs).set(Some(handler)));
    }

    /// Removes the handler, so an interrupt that is still in flight cannot call
    /// it after its owner is gone.
    pub(crate) fn clear(&self) {
        free(|cs| self.0.borrow(cs).set(None));
    }

    /// Calls the handler from interrupt context.
    pub(crate) fn call(&self) {
        // SAFETY: `set` and `clear` only run inside `free`, so the slot holds
        // either the previous or the new `fn()` and never a torn value; this runs
        // in a handler, where interrupts are masked already.
        let handler = unsafe { (*self.0.as_ptr()).get() };
        if let Some(handler) = handler {
            handler();
        }
    }
}

/// Disable machine interrupts until the returned guard is dropped.
///
/// Interrupts stay enabled in the CLIC; only the core's `MIE` bit is cleared,
/// so nesting with [`free`] and [`disable`] works as expected.
pub fn disable_all() -> InterruptGuard {
    let was_enabled = rt::disable();
    InterruptGuard { was_enabled }
}

/// Restores the interrupt state captured by [`disable_all`] when dropped.
pub struct InterruptGuard {
    was_enabled: bool,
}

impl Drop for InterruptGuard {
    fn drop(&mut self) {
        if self.was_enabled {
            // SAFETY: interrupts were enabled when the guard was created.
            unsafe { rt::enable() };
        }
    }
}
