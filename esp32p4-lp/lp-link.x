/*
 * ESP32-P4 LP core image layout.
 *
 * The LP core fetches from LP SRAM at 0x5010_8000. The first 0x80 bytes hold a
 * 32-entry vector table (`mtvec` points at it), and the reset vector sits at
 * +0x80 — that is the address written to `LP_SYS.LP_CORE_BOOT_ADDR` for the
 * direct boot path (see docs/lp-core.md §2.2).
 *
 *   0x5010_8000  +0x00   vector table (32 x 4 bytes)
 *   0x5010_8080  +0x80   _start / code / rodata / data
 *   ...                  .bss
 *   0x5010_F000  4 KB    stack (grows down from 0x5010_FC00)
 *   0x5010_FC00  1 KB    shared ABI (written by the HP core and the LP image)
 *
 * The HP core zeroes the whole 32 KB before loading an image, so `.bss` is
 * already zero when the LP core starts; `_start` clears it again so a plain
 * reset works too.
 */

ENTRY(_start)
EXTERN(main)

MEMORY
{
    LP_RAM (RWX) : ORIGIN = 0x50108000, LENGTH = 0x8000
}

/* Bytes reserved for the vector table before the reset vector. */
lp_vector_size = 0x80;
/* Stack top: the shared ABI starts here, so the stack has 4 KB below it. */
lp_stack_top   = 0x5010FC00;
lp_shared_base = 0x5010FC00;

SECTIONS
{
    .vectors ORIGIN(LP_RAM) : ALIGN(4)
    {
        KEEP(*(.vectors))
        . = ALIGN(4);
    } > LP_RAM

    .text ORIGIN(LP_RAM) + lp_vector_size : ALIGN(4)
    {
        KEEP(*(.text.entry))
        *(.text .text.*)
    } > LP_RAM

    .rodata : ALIGN(4)
    {
        *(.rodata .rodata.*)
        *(.srodata .srodata.*)
    } > LP_RAM

    .data : ALIGN(4)
    {
        _sdata = .;
        *(.data .data.*)
        *(.sdata .sdata.*)
        . = ALIGN(4);
        _edata = .;
    } > LP_RAM

    .bss (NOLOAD) : ALIGN(4)
    {
        _sbss = .;
        *(.bss .bss.*)
        *(.sbss .sbss.*)
        *(COMMON)
        . = ALIGN(4);
        _ebss = .;
    } > LP_RAM

    ASSERT(_start == ORIGIN(LP_RAM) + lp_vector_size,
           "esp32p4-lp: the reset vector must sit at image base + 0x80")
    ASSERT(. <= lp_stack_top - 0x1000,
           "esp32p4-lp: image overflows the 4 KB stack window")

    /DISCARD/ :
    {
        *(.eh_frame)
        *(.eh_frame_hdr)
        *(.comment)
    }
}

PROVIDE(__global_pointer$ = MIN(_sdata + 0x800, _edata));

/* Startup code. */
PROVIDE(_lp_stack_top = lp_stack_top);
PROVIDE(_lp_vector_table = ORIGIN(LP_RAM));
PROVIDE(_lp_shared_base = lp_shared_base);
