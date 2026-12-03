/* Second-stage bootloader memory layout.
 *
 * The ROM copies this image's segments into RAM and jumps to `_start`, so
 * everything here is RAM: `ROM` is where code and constants live (executed
 * straight from SRAM, no flash window involved), `RAM` holds the writable data,
 * the trap entry and the stack.
 *
 * The region starts at 0x4FFADFC0, which is exactly where the application's RAM
 * ends (`esp32p4-examples/memory.x`), so the two never overlap: the app's stack
 * grows down from that address and the bootloader's code starts there. It ends
 * at 0x4FFBFBB0, where the mask ROM keeps its own .data/.bss.
 */
MEMORY
{
    ROM : ORIGIN = 0x4FFADFC0, LENGTH = 0x8000
    RAM : ORIGIN = 0x4FFB5FC0, LENGTH = 0x9BF0
    SPM : ORIGIN = 0x30100000, LENGTH = 0x2000
}
