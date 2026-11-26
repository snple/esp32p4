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
    ori t0, t0, 1          /* vectored mode: interrupt n enters entry n */
    csrw mtvec, t0
    csrw mie, zero
    csrci mstatus, 8

    call main

after_main:
    j after_main
.size _start, . - _start

/* Every trap and interrupt enters here. The whole caller-saved set is saved
   because an interrupt returns to the interrupted instruction; the dispatcher
   gets `mcause` and `mepc`, and a non-zero return parks the core instead of
   resuming. */
.balign 4
.global _lp_trap
.type _lp_trap, @function
_lp_trap:
    addi sp, sp, -64
    sw ra,  0(sp)
    sw t0,  4(sp)
    sw t1,  8(sp)
    sw t2, 12(sp)
    sw t3, 16(sp)
    sw t4, 20(sp)
    sw t5, 24(sp)
    sw t6, 28(sp)
    sw a0, 32(sp)
    sw a1, 36(sp)
    sw a2, 40(sp)
    sw a3, 44(sp)
    sw a4, 48(sp)
    sw a5, 52(sp)
    sw a6, 56(sp)
    sw a7, 60(sp)

    csrr a0, mcause
    csrr a1, mepc
    call lp_trap_dispatch
    bnez a0, trap_park

    lw ra,  0(sp)
    lw t0,  4(sp)
    lw t1,  8(sp)
    lw t2, 12(sp)
    lw t3, 16(sp)
    lw t4, 20(sp)
    lw t5, 24(sp)
    lw t6, 28(sp)
    lw a0, 32(sp)
    lw a1, 36(sp)
    lw a2, 40(sp)
    lw a3, 44(sp)
    lw a4, 48(sp)
    lw a5, 52(sp)
    lw a6, 56(sp)
    lw a7, 60(sp)
    addi sp, sp, 64
    mret

trap_park:
    j trap_park
.size _lp_trap, . - _lp_trap
"#
);
