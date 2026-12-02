# The deep-sleep wake stub, as assembled into `STUB` in
# `esp32p4-hal/src/wake_stub.rs`.
#
# It sits in the workspace root next to `esp32p4.yaml` for the same reason that
# file does: both are inputs that produce checked-in code, not sources of a
# crate. `cargo xtask stub-image` assembles this file for rv32ima, compares the
# bytes with the driver's array, and rewrites the array with `--write`. The
# listing is the source of truth: the array is generated, not edited by hand.
#
# It is entered at 0x5010_8000 by the reset that ends a deep sleep, with no
# stack and no memory beyond LP SRAM. It counts the wake, records it, and either
# re-arms the RTC timer and sleeps again or clears the reset-vector select and
# jumps to the mask ROM.
#
# No compressed instructions: the image is assembled with rv32ima so every
# instruction is four bytes, which keeps the offsets below easy to read.
#
# Parameters, written by `wake_stub::install_sleeping` before the vector is
# cleared, all in words at PARAMS:

.equ PARAMS,      0x5010e000
.equ STACK_TOP,   0x5010f000     # top of the 4 KiB of LP SRAM above the params
.equ STUB_MAGIC,  0x53545542     # "STUB", the mark `wake_stub::ran` looks for

.equ P_COUNTER,   0x00        # wakes this stub has been entered for
.equ P_MAGIC,     0x04        # STUB_MAGIC, written on every entry
.equ P_WAKES,     0x08        # number of wakes to record before handing over
.equ P_TICKS_LO,  0x0c        # RTC timer period, low word
.equ P_TICKS_HI,  0x10        # RTC timer period, high word
.equ P_TABLE,     0x14        # (op, address, value) triples
.equ P_ENTRIES,   0x18        # number of triples
.equ P_TAR0_LO,   0x1c        # LP_TIMER.TAR0_LOW
.equ P_TAR0_HI,   0x20        # LP_TIMER.TAR0_HIGH, whose bit 31 arms the target
.equ P_BUF0_LO,   0x24        # LP_TIMER.MAIN_BUF0_LOW, the counter's snapshot
.equ P_BUF0_HI,   0x28        # LP_TIMER.MAIN_BUF0_HIGH
.equ P_UPDATE,    0x2c        # LP_TIMER.UPDATE, latches a snapshot
.equ P_INT_CLR,   0x30        # LP_TIMER.INT_CLR
.equ P_TAR0_EN,   0x34        # MAIN_TIMER_TAR_EN0, in TAR0_HIGH
.equ P_RESET_CTRL, 0x38       # LP_AON_CLKRST.HPCPU_RESET_CTRL0
.equ P_VECTOR_SEL, 0x3c       # its reset-vector select bit
.equ P_ROM_ENTRY, 0x40        # 0x4fc0_0000

.section .text
.globl wake_stub
wake_stub:
    # A stack of its own: the reset leaves none, and nothing below here may
    # touch HP memory, which is not powered up yet.
    lui     sp, (STACK_TOP >> 12)
    lui     s0, (PARAMS >> 12)

    # Record the wake: ++counter, then the magic beside it.
    lw      t0, P_COUNTER(s0)
    addi    t0, t0, 1
    sw      t0, P_COUNTER(s0)
    lui     t1, (STUB_MAGIC >> 12)
    addi    t1, t1, (STUB_MAGIC & 0xfff)
    sw      t1, P_MAGIC(s0)

    # Past the limit: hand the boot to the ROM.
    lw      t1, P_WAKES(s0)
    bgeu    t0, t1, hand_over

    # Next deadline = counter snapshot + period, as a 64-bit add.
    lw      t2, P_UPDATE(s0)
    li      t3, 1
    sw      t3, 0(t2)
    lw      t2, P_BUF0_LO(s0)
    lw      t3, 0(t2)
    lw      t2, P_BUF0_HI(s0)
    lw      t4, 0(t2)
    lw      t5, P_TICKS_LO(s0)
    add     t3, t3, t5
    sltu    t6, t3, t5
    lw      t5, P_TICKS_HI(s0)
    add     t4, t4, t5
    add     t4, t4, t6

    # Re-arm comparator 0: clear the enable, write the target, latch it with
    # UPDATE, then set the enable again.
    lw      t2, P_TAR0_HI(s0)
    lw      t5, 0(t2)
    lw      t6, P_TAR0_EN(s0)
    not     t6, t6
    and     t5, t5, t6
    sw      t5, 0(t2)
    lw      t2, P_TAR0_LO(s0)
    sw      t3, 0(t2)
    lw      t2, P_TAR0_HI(s0)
    and     t4, t4, t6
    sw      t4, 0(t2)
    lw      t2, P_UPDATE(s0)
    li      t3, 1
    sw      t3, 0(t2)
    lw      t2, P_TAR0_HI(s0)
    lw      t6, P_TAR0_EN(s0)
    or      t4, t4, t6
    sw      t4, 0(t2)
    lw      t2, P_INT_CLR(s0)
    li      t3, -1
    sw      t3, 0(t2)

    # Walk the table: op 0 writes, 1 ors, 2 and-nots, 3 spins for `value` rounds.
    lw      s1, P_TABLE(s0)
    lw      s2, P_ENTRIES(s0)
next:
    beqz    s2, park
    lw      t0, 0(s1)
    lw      t1, 4(s1)
    lw      t2, 8(s1)
    addi    s1, s1, 12
    addi    s2, s2, -1
    beqz    t0, op_write
    li      t3, 1
    beq     t0, t3, op_or
    li      t3, 2
    beq     t0, t3, op_and_not

op_spin:
    mv      t3, t2
spin:
    addi    t3, t3, -1
    bnez    t3, spin
    j       next

op_write:
    sw      t2, 0(t1)
    j       next

op_or:
    lw      t3, 0(t1)
    or      t3, t3, t2
    sw      t3, 0(t1)
    j       next

op_and_not:
    lw      t3, 0(t1)
    not     t2, t2
    and     t3, t3, t2
    sw      t3, 0(t1)
    j       next

    # The sleep request is out and the state machine is on its way; the core
    # has no clock to run on until it comes back, so park.
park:
    j       park

    # Point the reset vector back at the ROM and jump: the application boots as
    # it would after any other reset.
hand_over:
    lw      t0, P_RESET_CTRL(s0)
    lw      t1, 0(t0)
    lw      t2, P_VECTOR_SEL(s0)
    not     t2, t2
    and     t1, t1, t2
    sw      t1, 0(t0)
    lw      t3, P_ROM_ENTRY(s0)
    jr      t3
