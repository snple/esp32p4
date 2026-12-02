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
//! [`install`] only copies the image and switches the vector; producing the
//! image is the caller's build step. An image has to be linked at
//! [`IMAGE_BASE`], which is the same 32 KB LP SRAM an LP core image occupies —
//! a stub and an LP core program cannot both live at [`IMAGE_BASE`], because
//! both are entered there.
//!
//! # What it does not do yet
//!
//! Starting *another* sleep from the stub needs the sleep entry itself to run
//! from LP SRAM, which is not implemented: the entry path lives in flash (see
//! [`Pmu::deep_sleep`](crate::pmu::Pmu::deep_sleep)) and HP SRAM loses its
//! contents with the HP domain. A stub can therefore record and inspect, and
//! then either boot or park.

use esp32p4_pac::LP_AON_CLKRST;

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
