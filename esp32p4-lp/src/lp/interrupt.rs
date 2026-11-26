//! LP interrupt dispatch.
//!
//! The LP core is vectored: `mtvec` points at a 32-entry table and an
//! interrupt with id `n` enters entry `n` (TRM table 5.4-1). Every entry jumps
//! to the same stub in [`start`](super::start), which saves the caller-saved
//! registers, calls [`dispatch`] and returns with `mret` when dispatch says
//! the trap was an interrupt.
//!
//! Dispatch keys on `LP_INTR.STATUS` rather than on `mcause`: the ids in the
//! interrupt table (7, 17, 18, ...) are not the status bit positions
//! (14, 19, 20, ...), and the status register is what the drivers have to
//! clear anyway.

use core::sync::atomic::{AtomicUsize, Ordering};

use crate::regs::{
    LP_INTR_ST_ADC, LP_INTR_ST_GPIO, LP_INTR_ST_HP, LP_INTR_ST_I2C, LP_INTR_ST_MAILBOX,
    LP_INTR_ST_TIMER, LP_INTR_ST_UART, LP_INTR_ST_WDT, lp_intr,
};

/// LP CPU interrupt id of the UART (TRM table 5.4-1).
pub const UART: u8 = 7;
/// LP CPU interrupt id of the SPI controller.
pub const SPI: u8 = 11;
/// LP CPU interrupt id of the I2C controller.
pub const I2C: u8 = 17;
/// LP CPU interrupt id of the GPIO matrix.
pub const GPIO: u8 = 18;
/// LP CPU interrupt id of the ADC.
pub const ADC: u8 = 19;
/// LP CPU interrupt id of the mailbox.
pub const MAILBOX: u8 = 26;
/// LP CPU interrupt id of timer 0.
pub const TIMER: u8 = 27;
/// LP CPU interrupt id of the watchdog.
pub const WDT: u8 = 28;
/// LP CPU interrupt id of the HP core.
pub const HP: u8 = 30;

/// Number of handler slots: one per interrupt id.
const SLOTS: usize = 32;

static HANDLERS: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];

/// Status bits of `LP_INTR.STATUS` (SVD order) paired with their interrupt id.
const SOURCES: [(u32, u8); 8] = [
    (LP_INTR_ST_UART, UART),
    (LP_INTR_ST_I2C, I2C),
    (LP_INTR_ST_GPIO, GPIO),
    (LP_INTR_ST_ADC, ADC),
    (LP_INTR_ST_MAILBOX, MAILBOX),
    (LP_INTR_ST_TIMER, TIMER),
    (LP_INTR_ST_WDT, WDT),
    (LP_INTR_ST_HP, HP),
];

/// Installs `handler` for interrupt `id`.
///
/// The handler runs with machine interrupts disabled and must clear the
/// peripheral's interrupt status, otherwise the core re-enters immediately.
pub fn register(id: u8, handler: fn()) {
    HANDLERS[id as usize].store(handler as usize, Ordering::Release);
}

/// Reads `LP_INTR.STATUS`, the sources currently asserted.
pub fn pending() -> u32 {
    lp_intr().status.read()
}

/// Enables interrupt `id`.
///
/// The LP core does not use the standard machine-external scheme: `mie` bit `n`
/// enables the source listed as id `n` in TRM table 5.4-1, and the entry point
/// is `mtvec + 4 * n`. Enabling the global `mstatus.MIE` bit alone therefore
/// arms nothing.
pub fn enable(id: u8) {
    let mask = 1u32 << (id & 0x1f);
    // SAFETY: `mie` exists in machine mode, which is where LP images run.
    unsafe { core::arch::asm!("csrs mie, {}", in(reg) mask) };
}

/// Disables interrupt `id`.
pub fn disable(id: u8) {
    let mask = 1u32 << (id & 0x1f);
    // SAFETY: same as `enable`.
    unsafe { core::arch::asm!("csrc mie, {}", in(reg) mask) };
}

/// Enables machine interrupts globally.
pub fn enable_global() {
    // SAFETY: `mstatus` exists in machine mode.
    unsafe { core::arch::asm!("csrsi mstatus, 8") };
}

/// Disables machine interrupts globally.
pub fn disable_global() {
    // SAFETY: same as `enable_global`.
    unsafe { core::arch::asm!("csrci mstatus, 8") };
}

/// Runs the handlers for every source in `status`; returns when all are served.
fn dispatch(status: u32) {
    for (bit, id) in SOURCES {
        if status & bit == 0 {
            continue;
        }
        let handler = HANDLERS[id as usize].load(Ordering::Acquire);
        if handler == 0 {
            continue;
        }
        // SAFETY: `register` only ever stores a `fn()`, which is a valid
        // transmute target on this target.
        let handler: fn() = unsafe { core::mem::transmute(handler) };
        handler();
    }
}

/// Hands the run to [`dispatch`], or parks the core on an exception.
///
/// Called from the trap stub with the caller-saved registers already on the
/// stack; returning 0 resumes the interrupted code, a non-zero value parks the
/// core.
#[unsafe(no_mangle)]
pub extern "C" fn lp_trap_dispatch(cause: usize, epc: usize) -> usize {
    // Bit 31 set means an interrupt in the standard encoding; anything else is
    // an exception and there is no way back.
    let interrupt = cause & (1 << 31) != 0 || cause < 32;
    if interrupt {
        let status = pending();
        if status != 0 {
            dispatch(status);
            return 0;
        }
    }

    // SAFETY: the shared window is always mapped in LP SRAM.
    let shared = unsafe { crate::abi::LpShared::at(crate::abi::LP_SHARED_ADDR) };
    shared.publish_fault(cause as u32, epc as u32);
    1
}
