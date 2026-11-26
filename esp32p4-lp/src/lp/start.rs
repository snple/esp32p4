//! LP core startup: the vector table, the reset vector and the trap entry.
//!
//! The image is laid out by [`lp-link.x`](../lp-link.x): the vector table sits
//! at `0x5010_8000`, the reset entry at `0x5010_8080`. `mtvec` is pointed at the
//! table, so an interrupt with id `n` lands on the `n`-th entry; every entry
//! jumps to the same trap stub, which means the image behaves the same whether
//! the hardware adds `4 * n` or not.
//!
//! This module is `pub` so a firmware crate can pull it in with
//! `#[path]` when it is built outside Cargo's target selection, but the normal
//! path is simply building this crate for `riscv32imac-unknown-none-elf`.

use crate::abi::{LP_SHARED_ADDR, LpShared};

core::arch::global_asm!(
    r#"
/* 32 entries, one per LP interrupt id; all of them land on the trap stub. */
.section .vectors, "ax"
.balign 4
.global _lp_vector_table
.type _lp_vector_table, @function
_lp_vector_table:
    .rept 32
    j _lp_trap
    .endr
.size _lp_vector_table, . - _lp_vector_table

.section .text.entry, "ax"
.balign 4
.global _start
.type _start, @function
_start:
    .option push
    .option norelax
    la gp, __global_pointer$
    .option pop

    la sp, _lp_stack_top

    /* .bss is already zero after a load, but a bare reset must clear it too. */
    la t0, _sbss
    la t1, _ebss
clear_bss:
    bgeu t0, t1, bss_done
    sw zero, 0(t0)
    addi t0, t0, 4
    j clear_bss
bss_done:

    la t0, _lp_vector_table
    csrw mtvec, t0
    csrw mie, zero
    csrci mstatus, 8

    call main

after_main:
    j after_main
.size _start, . - _start

/* Every trap and interrupt enters here. Saving the caller-saved registers is
   enough because the default handler never returns. */
.balign 4
.global _lp_trap
.type _lp_trap, @function
_lp_trap:
    addi sp, sp, -32
    sw ra,  0(sp)
    sw t0,  4(sp)
    sw t1,  8(sp)
    sw t2, 12(sp)
    sw a0, 16(sp)
    sw a1, 20(sp)
    sw a2, 24(sp)
    sw a3, 28(sp)
    csrr a0, mcause
    csrr a1, mepc
    call lp_trap_handler
trap_park:
    j trap_park
.size _lp_trap, . - _lp_trap
"#
);

/// Default trap handler: publish the cause and park the core.
///
/// Replacing it requires an image that does not link this module: the LP image
/// does not use interrupts yet, so "record and stop" is the useful default. A
/// firmware that enables LP interrupts must provide its own handler.
#[unsafe(no_mangle)]
pub extern "C" fn lp_trap_handler(cause: usize, epc: usize) -> ! {
    // SAFETY: the shared window is always mapped in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_fault(cause as u32, epc as u32);
    loop {
        // SAFETY: `wfi` is available in machine mode.
        unsafe { core::arch::asm!("wfi") }
    }
}
