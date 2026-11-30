//! PSRAM PHY pad configuration.
//!
//! The PSRAM die is connected through dedicated MSPI pads that are *not* part
//! of `IO_MUX` (and therefore not in the PAC): they live in their own
//! `IOMUX_MSPI_PIN` block at `0x500E_1200`. Each data/clock/CS pad register
//! carries a drive strength field in `[13:12]` and a delay-line field in
//! `[7:4]`; on the two DQS pads the drive field sits at `[16:15]`, the sampling
//! phase at `[2:1]`, and the 90°/270° delay lines at `[10:7]` and `[20:17]`.
//! The DQS pads additionally need their output driver powered up (`XPD`, bit
//! 0), which is what enables the DDR strobe latch.
//!
//! The ROM bootloader does not touch these registers unless it initializes
//! PSRAM itself, so the full set is programmed here. The phase and delay-line
//! values are chosen by [`super::tuning`] at bring-up.

/// `IOMUX_MSPI_PIN` block base address.
const BASE: usize = 0x500e_1200;

/// Register offsets of the PSRAM pads.
const PSRAM_D: usize = 0x1c;
const PSRAM_Q: usize = 0x20;
const PSRAM_WP: usize = 0x24;
const PSRAM_HOLD: usize = 0x28;
const PSRAM_DQ4: usize = 0x2c;
const PSRAM_DQ5: usize = 0x30;
const PSRAM_DQ6: usize = 0x34;
const PSRAM_DQ7: usize = 0x38;
const PSRAM_DQS0: usize = 0x3c;
const PSRAM_CK: usize = 0x40;
const PSRAM_CS: usize = 0x44;
const PSRAM_DQ8: usize = 0x48;
const PSRAM_DQ9: usize = 0x4c;
const PSRAM_DQ10: usize = 0x50;
const PSRAM_DQ11: usize = 0x54;
const PSRAM_DQ12: usize = 0x58;
const PSRAM_DQ13: usize = 0x5c;
const PSRAM_DQ14: usize = 0x60;
const PSRAM_DQ15: usize = 0x64;
const PSRAM_DQS1: usize = 0x68;

/// The eight low data lines, clock and CS always exist.
const PADS_LOW: [usize; 10] = [
    PSRAM_D, PSRAM_Q, PSRAM_WP, PSRAM_HOLD, PSRAM_DQ4, PSRAM_DQ5, PSRAM_DQ6, PSRAM_DQ7, PSRAM_CK,
    PSRAM_CS,
];
/// The eight high data lines only exist on the 16-line interface.
const PADS_HIGH: [usize; 8] = [
    PSRAM_DQ8, PSRAM_DQ9, PSRAM_DQ10, PSRAM_DQ11, PSRAM_DQ12, PSRAM_DQ13, PSRAM_DQ14, PSRAM_DQ15,
];

/// Delay-line field of the data/clock/CS pads, `[7:4]`.
const DLC_SHIFT: u32 = 4;
const DLC_MASK: u32 = 0b1111 << DLC_SHIFT;
/// Sampling phase of the DQS pads, `[2:1]`.
const DQS_PHASE_SHIFT: u32 = 1;
const DQS_PHASE_MASK: u32 = 0b11 << DQS_PHASE_SHIFT;
/// 90°/270° delay lines of the DQS pads, `[10:7]` and `[20:17]`.
const DQS_DELAY90_SHIFT: u32 = 7;
const DQS_DELAY90_MASK: u32 = 0b1111 << DQS_DELAY90_SHIFT;
const DQS_DELAY270_SHIFT: u32 = 17;
const DQS_DELAY270_MASK: u32 = 0b1111 << DQS_DELAY270_SHIFT;

/// Drive strength field of the data/clock/CS pads, `[13:12]`.
const DRV_SHIFT: u32 = 12;
const DRV_MASK: u32 = 0b11 << DRV_SHIFT;
/// Drive strength field of the DQS pads, `[16:15]`; the DQS registers lay the
/// fields out differently from the data pads.
const DQS_DRV_SHIFT: u32 = 15;
const DQS_DRV_MASK: u32 = 0b11 << DQS_DRV_SHIFT;
/// 20 mA, matching the value IDF's timing calibration uses.
const DRV_20MA: u32 = 2;

/// DQS output driver enable.
const XPD: u32 = 1 << 0;

#[inline]
fn modify(offset: usize, f: impl FnOnce(u32) -> u32) {
    // SAFETY: `IOMUX_MSPI_PIN` is a fixed register block nobody else owns, and
    // the offsets are all inside it.
    let ptr = (BASE + offset) as *mut u32;
    unsafe { ptr.write_volatile(f(ptr.read_volatile())) };
}

#[inline]
fn set_drive_strength(offset: usize) {
    modify(offset, |v| (v & !DRV_MASK) | (DRV_20MA << DRV_SHIFT));
}

/// Powers the output stage of a DQS pad and sets its drive strength.
#[inline]
fn enable_dqs(offset: usize) {
    modify(offset, |v| {
        (v & !DQS_DRV_MASK) | (DRV_20MA << DQS_DRV_SHIFT) | XPD
    });
}

/// Configures every PSRAM pad for `mode`.
pub(crate) fn configure(is_hex: bool) {
    for offset in PADS_LOW {
        set_drive_strength(offset);
    }

    // The DQS pads also need their output stage powered.
    enable_dqs(PSRAM_DQS0);

    if is_hex {
        for offset in PADS_HIGH {
            set_drive_strength(offset);
        }
        enable_dqs(PSRAM_DQS1);
    }

    // Start from the power-on sampling point; the calibration moves it, and a
    // retry after a failed bring-up must not inherit the previous values.
    set_phase(is_hex, 0);
    set_delayline(is_hex, 0, 0);
}

/// The DQS pads that exist on the interface.
#[inline]
fn dqs_pads(is_hex: bool) -> &'static [usize] {
    if is_hex {
        &[PSRAM_DQS0, PSRAM_DQS1]
    } else {
        &[PSRAM_DQS0]
    }
}

/// Sets the DQS sampling phase (`0`–`3`, i.e. 67.5°/78.75°/90°/101.25°).
pub(crate) fn set_phase(is_hex: bool, phase: u32) {
    for &offset in dqs_pads(is_hex) {
        modify(offset, |v| {
            (v & !DQS_PHASE_MASK) | ((phase << DQS_PHASE_SHIFT) & DQS_PHASE_MASK)
        });
    }
}

/// Sets the delay line of every data/clock/CS pad and of the DQS pads.
pub(crate) fn set_delayline(is_hex: bool, data: u32, dqs: u32) {
    for offset in PADS_LOW {
        modify(offset, |v| {
            (v & !DLC_MASK) | ((data << DLC_SHIFT) & DLC_MASK)
        });
    }
    if is_hex {
        for offset in PADS_HIGH {
            modify(offset, |v| {
                (v & !DLC_MASK) | ((data << DLC_SHIFT) & DLC_MASK)
            });
        }
    }

    for &offset in dqs_pads(is_hex) {
        modify(offset, |v| {
            (v & !(DQS_DELAY90_MASK | DQS_DELAY270_MASK))
                | ((dqs << DQS_DELAY90_SHIFT) & DQS_DELAY90_MASK)
                | ((dqs << DQS_DELAY270_SHIFT) & DQS_DELAY270_MASK)
        });
    }
}
