//! LP pins: one LP IO MUX pad behind the LP GPIO matrix.
//!
//! A pin can be driven two ways. The LP GPIO peripheral's own output register
//! is the "simple GPIO" route: `LP_GPIO_FUNCn_OUT_SEL = 32` plus the enable
//! bit, and reading `LP_GPIO_IN` gives the pad back. The other way is one of
//! the 14 peripheral signals the matrix carries (TRM table 10.13-1), which is
//! how the UART, I2C, SPI and I2S reach a pad.
//!
//! Two pad bits are easy to miss. `LP_PAD_MUX_SEL` has to select the LP GPIO
//! matrix (1); with it at 0 the pad belongs to the HP GPIO block. And the
//! input path stays off unless `LP_PAD_FUN_IE` is set, so a pin configured
//! without it reads as 0 whatever the matrix selects.

use core::marker::PhantomData;

use crate::regs::{
    LP_CK_EN_LP_IOMUX, LP_GPIO_COUNT, LP_GPIO_IN_SEL_ONE, LP_GPIO_IN_SEL_SHIFT,
    LP_GPIO_IN_SEL_ZERO, LP_GPIO_INPUTS, LP_GPIO_OE_SEL, LP_GPIO_OUT_SEL_GPIO,
    LP_GPIO_OUT_SEL_SHIFT, LP_PAD_DRV_SHIFT, LP_PAD_FUN_IE, LP_PAD_MUX_SEL, LP_PAD_RDE, LP_PAD_RUE,
    LP_PIN_INT_TYPE_MASK, LP_PIN_INT_TYPE_SHIFT, LP_PIN_PAD_DRIVER, lp_gpio, lp_io_mux, lp_peri,
};

/// Number of LP pins: GPIO0..GPIO15.
pub const COUNT: usize = LP_GPIO_COUNT;

/// `LP_IOMUX_PADn_FUN_SEL` value that routes the pad to LP GPIO.
const FUN_GPIO: u32 = 1;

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
#[repr(u32)]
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
    lp_peri().clk_en.set(LP_CK_EN_LP_IOMUX);
    lp_gpio().clk_en.write(1);
    lp_io_mux().clk_en.write(1);
}

/// Configures the pad itself.
fn configure_pad(pin: u8, pull: Pull, drive: Drive, input: bool) {
    let iomux = lp_io_mux();
    iomux.pad[pin as usize].modify(|v| {
        let mut v = v & !(LP_PAD_RDE | LP_PAD_RUE | LP_PAD_FUN_IE | LP_PAD_MUX_SEL);
        v |= LP_PAD_MUX_SEL | ((drive as u32) << LP_PAD_DRV_SHIFT);
        v |= match pull {
            Pull::Floating => 0,
            Pull::Up => LP_PAD_RUE,
            Pull::Down => LP_PAD_RDE,
        };
        if input {
            v |= LP_PAD_FUN_IE;
        }
        v
    });
    // The function select is always LP GPIO here; the matrix picks the signal.
    iomux.pad[pin as usize].modify(|v| (v & !(0b11 << 5)) | (FUN_GPIO << 5));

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
        blocks();
        configure_pad(pin, pull, drive, false);
        // Simple GPIO output: the matrix takes LP_GPIO_OUT and the enable bit
        // is the output enable.
        let gpio = lp_gpio();
        gpio.func_out_sel[pin as usize]
            .write((LP_GPIO_OUT_SEL_GPIO << LP_GPIO_OUT_SEL_SHIFT) | LP_GPIO_OE_SEL);
        gpio.out_w1tc.write(1 << pin);
        gpio.enable_w1ts.write(1 << pin);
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
        lp_gpio().out_w1ts.write(1 << self.pin);
    }

    /// Drives the pin low.
    pub fn set_low(&mut self) {
        lp_gpio().out_w1tc.write(1 << self.pin);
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
        lp_gpio().out.read() & (1 << self.pin) != 0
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
        lp_gpio().enable_w1tc.write(1 << self.pin);
        LpPin::<Input>::new(self.pin, pull)
    }

    /// Turns the pin into an open-drain output with a pull-up.
    pub fn into_open_drain(self) -> LpPin<OpenDrain> {
        lp_gpio().pin[self.pin as usize].set(LP_PIN_PAD_DRIVER);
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
        lp_gpio().out_w1ts.write(1 << self.pin);
    }

    /// Pulls the line low.
    pub fn set_low(&mut self) {
        lp_gpio().out_w1tc.write(1 << self.pin);
    }

    /// The pad level, which is not the output register while another device
    /// holds the line.
    pub fn is_high(&self) -> bool {
        lp_gpio().input.read() & (1 << self.pin) != 0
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
        lp_gpio().input.read() & (1 << self.pin) != 0
    }

    /// Sets the condition that raises the pin's interrupt.
    pub fn set_event(&mut self, event: Event) {
        let gpio = lp_gpio();
        let pin = self.pin as usize;
        gpio.pin[pin]
            .modify(|v| (v & !LP_PIN_INT_TYPE_MASK) | ((event as u32) << LP_PIN_INT_TYPE_SHIFT));
        clear_interrupt(self.pin);
    }

    /// Whether this pin's interrupt status bit is set.
    pub fn event_pending(&self) -> bool {
        lp_gpio().status.read() & (1 << self.pin) != 0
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
        lp_gpio().enable_w1tc.write(1 << pin);
        Self {
            pin,
            _mode: PhantomData,
        }
    }
}

/// Clears `pin`'s interrupt status bit.
pub fn clear_interrupt(pin: u8) {
    lp_gpio().status_w1tc.write(1 << pin);
}

/// The raw `LP_GPIO_STATUS` bits, one per pin.
pub fn interrupt_status() -> u32 {
    lp_gpio().status.read()
}

/// Routes matrix input `signal` to `pin`.
pub fn connect_input(signal: InputSignal, pin: u8) {
    assert!(
        (signal as usize) < LP_GPIO_INPUTS,
        "invalid LP input signal"
    );
    blocks();
    lp_gpio().func_in_sel[signal as usize]
        .modify(|v| (v & !(0x3f << LP_GPIO_IN_SEL_SHIFT)) | ((pin as u32) << LP_GPIO_IN_SEL_SHIFT));
}

/// Drives matrix input `signal` with a constant level instead of a pin.
pub fn connect_input_const(signal: InputSignal, high: bool) {
    assert!(
        (signal as usize) < LP_GPIO_INPUTS,
        "invalid LP input signal"
    );
    let value = if high {
        LP_GPIO_IN_SEL_ONE
    } else {
        LP_GPIO_IN_SEL_ZERO
    };
    lp_gpio().func_in_sel[signal as usize]
        .modify(|v| (v & !(0x3f << LP_GPIO_IN_SEL_SHIFT)) | (value << LP_GPIO_IN_SEL_SHIFT));
}

/// Routes matrix output `signal` to `pin`.
///
/// The output enable comes from the peripheral (`OE_SEL = 0`), so an I2C
/// controller releases SDA between bytes and a UART leaves TXD driven.
pub fn connect_output(pin: u8, signal: OutputSignal) {
    blocks();
    lp_gpio().func_out_sel[pin as usize].write((signal as u32) << LP_GPIO_OUT_SEL_SHIFT);
}

/// Returns `pin` to the simple GPIO output route.
pub fn connect_output_gpio(pin: u8) {
    lp_gpio().func_out_sel[pin as usize]
        .write((LP_GPIO_OUT_SEL_GPIO << LP_GPIO_OUT_SEL_SHIFT) | LP_GPIO_OE_SEL);
}

/// Holds `pin` at its current level through a low-power state.
pub fn set_hold(pin: u8, hold: bool) {
    let iomux = lp_io_mux();
    if hold {
        iomux.hold.set(1 << pin);
    } else {
        iomux.hold.clear(1 << pin);
    }
}

/// Enables the pad's input hysteresis.
pub fn set_hysteresis(pin: u8, enabled: bool) {
    let iomux = lp_io_mux();
    if enabled {
        iomux.hys.set(1 << pin);
    } else {
        iomux.hys.clear(1 << pin);
    }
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
