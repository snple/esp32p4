//! LP pads an HP-side driver can hand to the LP core.
//!
//! The LP pads (`GPIO0..GPIO15`) belong to the LP IO MUX and the LP GPIO block,
//! and either core can drive them. What the HP side has to do before a sleep is
//! put the pad on the LP matrix, enable its output, and — for the `EXT_IO` wake
//! source — arm its wake-up bit. The wake logic then compares the pad's *level*
//! against `PMU_EXT_WAKEUP_LV` while the HP domain is gone, and any core that
//! moves the pad ends the sleep.
//!
//! This is the HP-side half of the loopback the `lp_pin_wake` example closes: an
//! LP image drives one of these pads during the sleep, and the wake is a real
//! pin edge rather than the "armed but never fired" case the earlier runs
//! covered.

use esp32p4_pac::{LP_GPIO, LP_IO_MUX, LP_PERI, lp_gpio, lp_io_mux, lp_peri};

use crate::gpio::InterruptType;

/// Number of LP pads.
pub const COUNT: u8 = 16;

/// `REG_GPIO_FUNC0_OE_SEL`: the output enable comes from this register.
const OE_SEL: u32 = 1 << 1;
/// `REG_GPIO_FUNC0_OUT_SEL` value for "the simple GPIO output register".
const OUT_SEL_GPIO: u32 = 32;
/// `FUNC0_OUT_SEL_CFG` inside `LP_GPIO`.
const FUNC_OUT_BASE: usize = 0xf4;
/// `PIN0` inside `LP_GPIO`.
const PIN_BASE: usize = 0x34;

fn pad(pin: u8) -> &'static lp_io_mux::Pad0 {
    const PAD_BASE: usize = 0x08;
    let _: () = assert!(core::mem::offset_of!(lp_io_mux::RegisterBlock, pad0) == PAD_BASE);
    // SAFETY: `PADn` is `PAD0` plus 4 * n, and every pad register is inside
    // `LP_IO_MUX`.
    unsafe {
        &*((LP_IO_MUX::PTR as *const u8).add(PAD_BASE + 4 * pin as usize) as *const lp_io_mux::Pad0)
    }
}

fn gpio() -> &'static lp_gpio::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_GPIO::PTR }
}

/// Makes `pin` an LP GPIO output the LP core can drive, and arms its wake-up
/// bit for [`Pmu::wakeup_pins`](crate::pmu::Pmu::wakeup_pins).
///
/// The pad starts low, which is the level a level-triggered `EXT_IO` wake has to
/// see first: arming a source whose pin is already at the wake level ends the
/// sleep immediately.
///
/// # Panics
///
/// Panics when `pin` is 16 or above.
pub fn arm_wakeup_output(pin: u8) {
    assert!(pin < COUNT, "LP GPIO only has pins 0..=15");

    // The LP peripheral domain's clock for the IO MUX and the GPIO block.
    let peri = unsafe { &*LP_PERI::PTR };
    peri.clk_en
        .modify_bits(|v| v | lp_peri::ClkEn::CK_EN_LP_IOMUX);
    gpio().clk_en.write_bits(1);
    // SAFETY: `LP_IO_MUX` is a fixed block; its clock enable is in the same
    // register block as the pads.
    unsafe { &*LP_IO_MUX::PTR }.clk_en.write_bits(1);

    // Pad: LP matrix (`MUX_SEL`), LP GPIO function, input enabled so the wake
    // logic sees the pad's level, driven at a modest strength.
    pad(pin).modify_bits(|v| {
        (v & !(lp_io_mux::Pad0::REG_PAD0_FUN_SEL_MASK
            | lp_io_mux::Pad0::REG_PAD0_MUX_SEL
            | lp_io_mux::Pad0::REG_PAD0_FUN_IE
            | lp_io_mux::Pad0::REG_PAD0_RDE
            | lp_io_mux::Pad0::REG_PAD0_RUE))
            | (1 << lp_io_mux::Pad0::REG_PAD0_FUN_SEL_OFFSET)
            | lp_io_mux::Pad0::REG_PAD0_MUX_SEL
            | lp_io_mux::Pad0::REG_PAD0_FUN_IE
    });

    // Simple GPIO output: the matrix takes the GPIO output register and the
    // enable bit is the output enable.
    let _ = &gpio().func0_out_sel_cfg;
    // `FUNCn_OUT_SEL_CFG` is one register per pin, four bytes apart.
    unsafe {
        let func = (LP_GPIO::PTR as *mut u8).add(FUNC_OUT_BASE + 4 * pin as usize) as *mut u32;
        func.write_volatile(
            (OUT_SEL_GPIO << lp_gpio::Func0OutSelCfg::REG_GPIO_FUNC0_OUT_SEL_OFFSET) | OE_SEL,
        );
    }

    gpio().out_w1tc.write_bits(1 << pin);
    gpio().enable_w1ts.write_bits(1 << pin);

    // The wake-up bit of the pad itself, and the event it may have left behind.
    // `PINn`: four bytes apart from `PIN0`, with the wake-up bit at [0].
    unsafe {
        let pin_reg = (LP_GPIO::PTR as *mut u8).add(PIN_BASE + 4 * pin as usize) as *mut u32;
        pin_reg.write_volatile(pin_reg.read_volatile() | 1);
    }
    gpio().status_w1tc.write_bits(1 << pin);
}

/// Sets the level of a pad [`arm_wakeup_output`] turned into an output.
///
/// The HP side can drive the same register the LP core does, which makes a pad
/// level something a test can put where it wants before asking for a sleep —
/// the `EXT_IO` comparator looks at the pad, not at who drives it.
///
/// # Panics
///
/// Panics when `pin` is 16 or above.
pub fn drive(pin: u8, high: bool) {
    assert!(pin < COUNT, "LP GPIO only has pins 0..=15");
    if high {
        gpio().out_w1ts.write_bits(1 << pin);
    } else {
        gpio().out_w1tc.write_bits(1 << pin);
    }
}

/// Turns on the clock the LP pads' wake-up detector samples on.
///
/// The detector is part of the always-on domain, but it samples the pads on the
/// LP IO clock, which comes out of reset off. ESP-IDF does the same before a
/// sleep that arms a pad source (`rtcio_ll_enable_io_clock` plus
/// `io_mux_enable_lp_io_clock`).
pub(crate) fn enable_wakeup_sampling() {
    let peri = unsafe { &*LP_PERI::PTR };
    peri.clk_en
        .modify_bits(|v| v | lp_peri::ClkEn::CK_EN_LP_IOMUX);
    unsafe { &*LP_IO_MUX::PTR }.clk_en.write_bits(1);
    gpio().clk_en.write_bits(1);
}

/// Arms one pad's own detector in the LP GPIO block (`LP_GPIO_PINn`).
///
/// That block's `INT_TYPE` takes edges as well as levels, and an edge is latched
/// until `EDGE_WAKEUP_CLR`; a latch left over from an earlier session would end
/// the next sleep at once, so it is dropped here.
pub(crate) fn configure_wakeup(pin: u8, trigger: InterruptType) {
    assert!(pin < COUNT, "LP GPIO only has pins 0..=15");
    // SAFETY: `PINn` is `PIN0` plus 4 * n, and the block has all 16.
    let pin_reg = unsafe {
        let base = LP_GPIO::PTR as *mut u8;
        &mut *(base.add(PIN_BASE + 4 * pin as usize) as *mut u32)
    };
    let armed = (*pin_reg
        & !(lp_gpio::Pin0::REG_GPIO_PIN0_INT_TYPE_MASK
            | lp_gpio::Pin0::REG_GPIO_PIN0_WAKEUP_ENABLE_MASK))
        | ((trigger as u32) << lp_gpio::Pin0::REG_GPIO_PIN0_INT_TYPE_OFFSET)
        | lp_gpio::Pin0::REG_GPIO_PIN0_WAKEUP_ENABLE;
    *pin_reg = armed | lp_gpio::Pin0::REG_GPIO_PIN0_EDGE_WAKEUP_CLR;
    *pin_reg = armed;
}

/// The pads whose wake-up condition was met, as a bitmap.
///
/// This is the LP GPIO block's own status, the one
/// [`Pmu::wakeup_lp_gpio`](crate::pmu::Pmu::wakeup_lp_gpio) leaves behind and the
/// one ESP-IDF's `esp_sleep_get_gpio_wakeup_status` reads. The HP pads' level
/// detector is a different block with a different status register: that one
/// latches into `GPIO_STATUS`, which
/// [`Pin::interrupt_status`](crate::gpio::Pin::interrupt_status) reads, and it
/// leaves this register clear.
pub fn wakeup_status() -> u16 {
    gpio().status.read_bits() as u16
}

/// Drops the status bits a previous wake left behind.
pub(crate) fn clear_wakeup_status() {
    gpio().status_w1tc.write_bits(u16::MAX as u32);
}
