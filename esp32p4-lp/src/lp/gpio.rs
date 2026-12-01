//! LP pins: one LP IO MUX pad behind the LP GPIO matrix.
//!
//! A pin can be driven two ways. The LP GPIO peripheral's own output register
//! is the "simple GPIO" route: `FUNCn_OUT_SEL = 32` plus the enable bit, and
//! reading `LP_GPIO_IN` gives the pad back. The other way is one of the 14
//! peripheral signals the matrix carries (TRM table 10.13-1), which is how the
//! UART, I2C, SPI and I2S reach a pad.
//!
//! Two pad bits are easy to miss. `LP_PAD_MUX_SEL` has to select the LP GPIO
//! matrix (1); with it at 0 the pad belongs to the HP GPIO block. And the
//! input path stays off unless `LP_PAD_FUN_IE` is set, so a pin configured
//! without it reads as 0 whatever the matrix selects.
//!
//! Everything here is indexed by pin number, which the PAC cannot express: it
//! spells every `PINn`/`FUNCn`/`PADn` register out as a separate field. The
//! per-register bit definitions come from the PAC; the offsets that turn a pin
//! number into a register are checked against the PAC layout at compile time
//! with `offset_of!`, so a wrong stride fails the build instead of the board.

use core::marker::PhantomData;

use esp32p4_pac::common::VolatileCell;
use esp32p4_pac::{
    LP_GPIO, LP_IO_MUX, LP_PERI,
    lp_gpio::{self, Func0InSelCfg, Func0OutSelCfg, Pin0},
    lp_io_mux::{self, Pad0},
    lp_peri::ClkEn,
};

/// Number of LP pins: GPIO0..GPIO15.
pub const COUNT: usize = 16;

/// Offset of `LP_GPIO_PIN0` inside the LP GPIO block.
const PIN_BASE: usize = 0x34;
/// Offset of `LP_GPIO_FUNC0_IN_SEL_CFG`.
const FUNC_IN_BASE: usize = 0x74;
/// Offset of `LP_GPIO_FUNC0_OUT_SEL_CFG`.
const FUNC_OUT_BASE: usize = 0xf4;
/// Offset of `LP_IOMUX_PAD0`.
const PAD_BASE: usize = 0x08;
/// Offset of `LP_GPIO_IN`. The register map leaves this register unnamed, so the PAC has
/// no field for it; `PIN0` at 0x34 right after it anchors the offset.
const IN_REG: usize = 0x30;

const _: () = assert!(core::mem::offset_of!(lp_gpio::RegisterBlock, pin0) == PIN_BASE);
const _: () = assert!(core::mem::offset_of!(lp_gpio::RegisterBlock, pin15) == PIN_BASE + 4 * 15);
const _: () =
    assert!(core::mem::offset_of!(lp_gpio::RegisterBlock, func0_in_sel_cfg) == FUNC_IN_BASE);
const _: () = assert!(
    core::mem::offset_of!(lp_gpio::RegisterBlock, func13_in_sel_cfg) == FUNC_IN_BASE + 4 * 13
);
const _: () =
    assert!(core::mem::offset_of!(lp_gpio::RegisterBlock, func0_out_sel_cfg) == FUNC_OUT_BASE);
const _: () = assert!(
    core::mem::offset_of!(lp_gpio::RegisterBlock, func15_out_sel_cfg) == FUNC_OUT_BASE + 4 * 15
);
const _: () = assert!(core::mem::offset_of!(lp_io_mux::RegisterBlock, pad0) == PAD_BASE);
const _: () = assert!(core::mem::offset_of!(lp_io_mux::RegisterBlock, pad15) == PAD_BASE + 4 * 15);

/// `LP_GPIO_FUNCn_OUT_SEL` value that routes the output register to the pad.
pub const OUT_SEL_GPIO: u32 = 32;

/// `LP_GPIO_FUNCn_IN_SEL` value that reads a constant 0.
pub const IN_SEL_ZERO: u32 = 16;
/// `LP_GPIO_FUNCn_IN_SEL` value that reads a constant 1.
pub const IN_SEL_ONE: u32 = 24;

/// `LP_IOMUX_PADn_FUN_SEL` value that routes the pad to LP GPIO.
const FUN_GPIO: u32 = 1;

fn gpio() -> &'static lp_gpio::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_GPIO::PTR }
}

fn iomux() -> &'static lp_io_mux::RegisterBlock {
    // SAFETY: a fixed MMIO block.
    unsafe { &*LP_IO_MUX::PTR }
}

/// A `u32` register at `offset` from a block base.
///
/// # Safety
///
/// `offset` must be inside the block and 4-byte aligned.
#[inline(always)]
unsafe fn at(base: *const u8, offset: usize) -> &'static VolatileCell<u32> {
    // SAFETY: guaranteed by the caller and the `offset_of!` assertions above.
    unsafe { &*(base.add(offset) as *const VolatileCell<u32>) }
}

#[inline(always)]
fn input_reg() -> &'static VolatileCell<u32> {
    // SAFETY: 0x30 is LP_GPIO_IN, see the PIN0 assertion below.
    unsafe { at(LP_GPIO::PTR as *const u8, IN_REG) }
}

#[inline(always)]
fn pin_reg(pin: u8) -> &'static VolatileCell<u32> {
    // SAFETY: 0x34 + 4 * 15 is the last PIN register, see the assertions.
    unsafe { at(LP_GPIO::PTR as *const u8, PIN_BASE + 4 * pin as usize) }
}

#[inline(always)]
fn func_in_reg(index: u8) -> &'static VolatileCell<u32> {
    // SAFETY: 0x74 + 4 * 13 is the last input select.
    unsafe { at(LP_GPIO::PTR as *const u8, FUNC_IN_BASE + 4 * index as usize) }
}

#[inline(always)]
fn func_out_reg(pin: u8) -> &'static VolatileCell<u32> {
    // SAFETY: 0xf4 + 4 * 15 is the last output select.
    unsafe { at(LP_GPIO::PTR as *const u8, FUNC_OUT_BASE + 4 * pin as usize) }
}

#[inline(always)]
fn pad_reg(pin: u8) -> &'static VolatileCell<u32> {
    // SAFETY: 0x08 + 4 * 15 is PAD15.
    unsafe { at(LP_IO_MUX::PTR as *const u8, PAD_BASE + 4 * pin as usize) }
}

/// Pad pull resistor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    /// No pull: the pad floats unless something drives it.
    Floating,
    /// Pull up.
    Up,
    /// Pull down.
    Down,
}

/// Pad drive strength.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    /// About 5 mA.
    I5 = 0,
    /// About 10 mA.
    I10 = 1,
    /// About 20 mA.
    I20 = 2,
    /// About 40 mA.
    I40 = 3,
}

/// The condition that raises the pin's interrupt.
///
/// The values are the `LP_GPIO_PINn_INT_TYPE` encoding; the LP GPIO block has
/// no per-pin interrupt enable, so a pin's status bit goes straight to
/// `LP_GPIO_INTR` and `LP_INTR.STATUS`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The pin never raises an interrupt.
    Disabled = 0,
    /// Low-to-high edge.
    Rising = 1,
    /// High-to-low edge.
    Falling = 2,
    /// Either edge.
    AnyEdge = 3,
    /// While the pin reads low.
    LowLevel = 4,
    /// While the pin reads high.
    HighLevel = 5,
}

/// A peripheral input, as indexed by `LP_GPIO_FUNCn_IN_SEL` (TRM 10.13-1).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum InputSignal {
    /// I2C SCL.
    I2cScl = 0,
    /// I2C SDA.
    I2cSda = 1,
    /// UART RXD.
    UartRxd = 2,
    /// UART CTS.
    UartCts = 3,
    /// UART DSR.
    UartDsr = 4,
    /// SPI clock.
    SpiClk = 5,
    /// SPI chip select.
    SpiCs = 6,
    /// SPI data (MOSI).
    SpiData = 7,
    /// SPI data (MISO).
    SpiQuad = 8,
    /// I2S input bit clock.
    I2sIbitClk = 9,
    /// I2S input serial data.
    I2sIData = 10,
    /// I2S input word select.
    I2sIws = 11,
    /// I2S output bit clock.
    I2sObitClk = 12,
    /// I2S output word select.
    I2sOws = 13,
}

/// A peripheral output, as indexed by `LP_GPIO_FUNCn_OUT_SEL` (TRM 10.13-1).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum OutputSignal {
    /// I2C SCL; the output enable comes from the peripheral.
    I2cScl = 0,
    /// I2C SDA.
    I2cSda = 1,
    /// UART TXD.
    UartTxd = 2,
    /// UART RTS.
    UartRts = 3,
    /// UART DTR.
    UartDtr = 4,
    /// SPI clock.
    SpiClk = 5,
    /// SPI chip select.
    SpiCs = 6,
    /// SPI data (MOSI).
    SpiData = 7,
    /// SPI data (MISO).
    SpiQuad = 8,
    /// I2S input bit clock.
    I2sIbitClk = 9,
    /// I2S output serial data.
    I2sOdata = 10,
    /// I2S input word select.
    I2sIws = 11,
    /// I2S output bit clock.
    I2sObitClk = 12,
    /// I2S output word select.
    I2sOws = 13,
}

/// Pin mode markers.
pub struct Input;
/// Pin mode markers.
pub struct Output;
/// Pin mode markers.
pub struct OpenDrain;
/// Pin mode markers.
pub struct Analog;

/// One LP pin in mode `M`.
pub struct LpPin<M> {
    pin: u8,
    _mode: PhantomData<M>,
}

/// A push-pull output, for code written before the pin model existed.
pub type LpOutput = LpPin<Output>;

fn blocks() {
    // SAFETY: fixed MMIO blocks.
    let peri = unsafe { &*LP_PERI::PTR };
    peri.clk_en.modify_bits(|v| v | ClkEn::CK_EN_LP_IOMUX);
    gpio().clk_en.write_bits(1);
    iomux().clk_en.write_bits(1);
}

fn configure_pad(pin: u8, pull: Pull, drive: Drive, input: bool) {
    configure_pad_function(pin, pull, drive, input, FUN_GPIO);
}

/// Configures the pad with an explicit `FUN_SEL`: 1 is LP GPIO (the matrix
/// picks the signal), 0 is the pad's LP IO MUX function — for GPIO14/15 that
/// is LP UART TXD/RXD.
fn configure_pad_function(pin: u8, pull: Pull, drive: Drive, input: bool, fun_sel: u32) {
    let clear = Pad0::REG_PAD0_RDE
        | Pad0::REG_PAD0_RUE
        | Pad0::REG_PAD0_FUN_IE
        | Pad0::REG_PAD0_MUX_SEL
        | Pad0::REG_PAD0_FUN_SEL_MASK
        | Pad0::REG_PAD0_DRV_MASK;
    let pull_bits = match pull {
        Pull::Floating => 0,
        Pull::Up => Pad0::REG_PAD0_RUE,
        Pull::Down => Pad0::REG_PAD0_RDE,
    };
    let mut value = (drive as u32) << Pad0::REG_PAD0_DRV_OFFSET;
    value |= pull_bits | Pad0::REG_PAD0_MUX_SEL | (fun_sel << Pad0::REG_PAD0_FUN_SEL_OFFSET);
    if input {
        value |= Pad0::REG_PAD0_FUN_IE;
    }
    pad_reg(pin).modify_bits(|v| (v & !clear) | value);

    // Clear any event the pad raised while it was being reconfigured.
    clear_interrupt(pin);
}

impl LpPin<Output> {
    /// Configures `pin` as a push-pull output, starting low.
    ///
    /// # Panics
    ///
    /// Panics when `pin` is not one of GPIO0..GPIO15.
    pub fn new(pin: u8) -> Self {
        Self::with_config(pin, Drive::I20, Pull::Floating)
    }

    /// Configures `pin` as a push-pull output with an explicit drive strength
    /// and pull.
    pub fn with_config(pin: u8, drive: Drive, pull: Pull) -> Self {
        assert!((pin as usize) < COUNT, "LP GPIO only has pins 0..=15");
        blocks();
        configure_pad(pin, pull, drive, false);
        // Simple GPIO output: the matrix takes LP_GPIO_OUT and the enable bit
        // is the output enable.
        func_out_reg(pin).write_bits(
            (OUT_SEL_GPIO << Func0OutSelCfg::REG_GPIO_FUNC0_OUT_SEL_OFFSET)
                | Func0OutSelCfg::REG_GPIO_FUNC0_OE_SEL,
        );
        gpio().out_w1tc.write_bits(1 << pin);
        gpio().enable_w1ts.write_bits(1 << pin);
        Self {
            pin,
            _mode: PhantomData,
        }
    }

    /// The pin number.
    pub fn pin(&self) -> u8 {
        self.pin
    }

    /// Drives the pin high.
    pub fn set_high(&mut self) {
        gpio().out_w1ts.write_bits(1 << self.pin);
    }

    /// Drives the pin low.
    pub fn set_low(&mut self) {
        gpio().out_w1tc.write_bits(1 << self.pin);
    }

    /// Drives `high` or `low`.
    pub fn set_level(&mut self, high: bool) {
        if high {
            self.set_high();
        } else {
            self.set_low();
        }
    }

    /// Reads back the output register.
    pub fn is_high(&self) -> bool {
        gpio().out.read_bits() & (1 << self.pin) != 0
    }

    /// Flips the output level.
    pub fn toggle(&mut self) {
        if self.is_high() {
            self.set_low();
        } else {
            self.set_high();
        }
    }

    /// Releases the output and turns the pin into an input.
    pub fn into_input(self, pull: Pull) -> LpPin<Input> {
        gpio().enable_w1tc.write_bits(1 << self.pin);
        LpPin::<Input>::new(self.pin, pull)
    }

    /// Turns the pin into an open-drain output with a pull-up.
    pub fn into_open_drain(self) -> LpPin<OpenDrain> {
        pin_reg(self.pin).modify_bits(|v| v | Pin0::REG_GPIO_PIN0_PAD_DRIVER);
        LpPin::<OpenDrain> {
            pin: self.pin,
            _mode: PhantomData,
        }
    }
}

impl LpPin<OpenDrain> {
    /// Configures `pin` as an open-drain output with a pull-up, releasing the
    /// line.
    pub fn new(pin: u8) -> Self {
        let mut output = LpPin::<Output>::with_config(pin, Drive::I20, Pull::Up);
        output.set_high();
        output.into_open_drain()
    }

    /// Releases the line (the pull-up brings it high).
    pub fn set_high(&mut self) {
        gpio().out_w1ts.write_bits(1 << self.pin);
    }

    /// Pulls the line low.
    pub fn set_low(&mut self) {
        gpio().out_w1tc.write_bits(1 << self.pin);
    }

    /// The pad level, which is not the output register while another device
    /// holds the line.
    pub fn is_high(&self) -> bool {
        input_reg().read_bits() & (1 << self.pin) != 0
    }
}

impl LpPin<Input> {
    /// Configures `pin` as an input with `pull`.
    ///
    /// # Panics
    ///
    /// Panics when `pin` is not one of GPIO0..GPIO15.
    pub fn new(pin: u8, pull: Pull) -> Self {
        assert!((pin as usize) < COUNT, "LP GPIO only has pins 0..=15");
        blocks();
        configure_pad(pin, pull, Drive::I20, true);
        Self {
            pin,
            _mode: PhantomData,
        }
    }

    /// The pin number.
    pub fn pin(&self) -> u8 {
        self.pin
    }

    /// The pad level.
    pub fn is_high(&self) -> bool {
        input_reg().read_bits() & (1 << self.pin) != 0
    }

    /// Sets the condition that raises the pin's interrupt.
    pub fn set_event(&mut self, event: Event) {
        let offset = Pin0::REG_GPIO_PIN0_INT_TYPE_OFFSET;
        let mask = Pin0::REG_GPIO_PIN0_INT_TYPE_MASK;
        pin_reg(self.pin).modify_bits(|v| (v & !mask) | ((event as u32) << offset));
        clear_interrupt(self.pin);
    }

    /// Whether this pin's interrupt status bit is set.
    pub fn event_pending(&self) -> bool {
        gpio().status.read_bits() & (1 << self.pin) != 0
    }

    /// Clears this pin's interrupt status bit.
    pub fn clear_event(&self) {
        clear_interrupt(self.pin);
    }

    /// Turns the pin into a push-pull output.
    pub fn into_output(self, drive: Drive) -> LpPin<Output> {
        LpPin::<Output>::with_config(self.pin, drive, Pull::Floating)
    }
}

impl LpPin<Analog> {
    /// Hands the pad to its analog function: no input enable, no pulls.
    pub fn new(pin: u8) -> Self {
        blocks();
        configure_pad(pin, Pull::Floating, Drive::I5, false);
        gpio().enable_w1tc.write_bits(1 << pin);
        Self {
            pin,
            _mode: PhantomData,
        }
    }
}

/// Clears `pin`'s interrupt status bit.
pub fn clear_interrupt(pin: u8) {
    gpio().status_w1tc.write_bits(1 << pin);
}

/// The raw `LP_GPIO_IN` word: one live pad level per pin.
pub fn input_level() -> u32 {
    input_reg().read_bits()
}

/// The raw `LP_GPIO_STATUS` bits, one per pin.
pub fn interrupt_status() -> u32 {
    gpio().status.read_bits()
}

/// Routes matrix input `signal` to `pin`.
///
/// `SIGn_IN_SEL` has to be set as well: without it the peripheral keeps reading
/// its own direct input instead of the matrix, which is what TRM 10.4.7 asks
/// for in its first step and what made a matrix UART look dead while the IO MUX
/// direct route worked.
pub fn connect_input(signal: InputSignal, pin: u8) {
    let offset = Func0InSelCfg::REG_GPIO_FUNC0_IN_SEL_OFFSET;
    let mask = Func0InSelCfg::REG_GPIO_FUNC0_IN_SEL_MASK;
    func_in_reg(signal as u8).modify_bits(|v| {
        (v & !mask) | ((pin as u32) << offset) | Func0InSelCfg::REG_GPIO_SIG0_IN_SEL
    });
}

/// Leaves `signal` on the peripheral's own IO MUX input.
///
/// Clears `SIGn_IN_SEL`, which is what makes the LP UART take RXD from the
/// pad's direct function instead of the matrix.
pub fn disconnect_input(signal: InputSignal) {
    func_in_reg(signal as u8).modify_bits(|v| v & !Func0InSelCfg::REG_GPIO_SIG0_IN_SEL);
}

/// Reads the raw `FUNCn_IN_SEL` configuration word, for diagnostics.
pub fn input_select(signal: InputSignal) -> u32 {
    func_in_reg(signal as u8).read_bits()
}

/// Reads the raw `FUNCn_OUT_SEL` configuration word, for diagnostics.
pub fn output_select(pin: u8) -> u32 {
    func_out_reg(pin).read_bits()
}

/// Drives matrix input `signal` with a constant level instead of a pin.
///
/// Selects `IN_SEL_ONE`/`IN_SEL_ZERO`, which is how TRM 10.4.7.2 spells a
/// constant level: a value outside the 0..15 pin range rather than a pad.
pub fn connect_input_const(signal: InputSignal, high: bool) {
    let offset = Func0InSelCfg::REG_GPIO_FUNC0_IN_SEL_OFFSET;
    let mask = Func0InSelCfg::REG_GPIO_FUNC0_IN_SEL_MASK;
    let value = if high { IN_SEL_ONE } else { IN_SEL_ZERO };
    func_in_reg(signal as u8)
        .modify_bits(|v| (v & !mask) | (value << offset) | Func0InSelCfg::REG_GPIO_SIG0_IN_SEL);
}

/// Routes matrix output `signal` to `pin`.
///
/// The output enable comes from the peripheral (`OE_SEL = 0`), so an I2C
/// controller releases SDA between bytes and a UART leaves TXD driven.
pub fn connect_output(pin: u8, signal: OutputSignal) {
    blocks();
    func_out_reg(pin).write_bits((signal as u32) << Func0OutSelCfg::REG_GPIO_FUNC0_OUT_SEL_OFFSET);
}

/// Returns `pin` to the simple GPIO output route.
pub fn connect_output_gpio(pin: u8) {
    func_out_reg(pin).write_bits(
        (OUT_SEL_GPIO << Func0OutSelCfg::REG_GPIO_FUNC0_OUT_SEL_OFFSET)
            | Func0OutSelCfg::REG_GPIO_FUNC0_OE_SEL,
    );
}

/// Configures `pin` as a pad for a peripheral output: matrix function, no
/// input path, medium drive.
pub fn route_output_pad(pin: u8) {
    blocks();
    configure_pad(pin, Pull::Floating, Drive::I20, false);
}

/// Configures `pin` as a pad for a peripheral input: matrix function with the
/// input path on.
pub fn route_input_pad(pin: u8, pull: Pull) {
    blocks();
    configure_pad(pin, pull, Drive::I20, true);
}

/// Routes `pin` through the LP IO MUX direct function 0 instead of the matrix.
///
/// Only GPIO14 and GPIO15 have a peripheral on function 0: LP UART TXD and
/// RXD. Every other pad's function 0 is LP GPIO.
pub fn route_direct_output(pin: u8) {
    blocks();
    configure_pad_function(pin, Pull::Floating, Drive::I20, false, 0);
}

/// Like [`route_direct_output`], with the input path on.
pub fn route_direct_input(pin: u8, pull: Pull) {
    blocks();
    configure_pad_function(pin, pull, Drive::I20, true, 0);
}

/// Holds `pin` at its current level through a low-power state.
pub fn set_hold(pin: u8, hold: bool) {
    let iomux = iomux();
    let bit = 1 << pin;
    if hold {
        iomux.lp_pad_hold.modify_bits(|v| v | bit);
    } else {
        iomux.lp_pad_hold.modify_bits(|v| v & !bit);
    }
}

/// Enables the pad's input hysteresis.
pub fn set_hysteresis(pin: u8, enabled: bool) {
    let iomux = iomux();
    let bit = 1 << pin;
    if enabled {
        iomux.lp_pad_hys.modify_bits(|v| v | bit);
    } else {
        iomux.lp_pad_hys.modify_bits(|v| v & !bit);
    }
}
