//! LP GPIO output.
//!
//! LP GPIO is a 16-pin port with the same register shape as the HP one, but its
//! pads live in the LP IO MUX (`LP_IOMUX_PAD0..15`). Routing a pad to the LP
//! GPIO matrix takes `MUX_SEL = 1`; "simple GPIO output" then means output
//! select `32` in the LP matrix plus the enable bit, exactly like the HP side's
//! select `256`.
//!
//! Only GPIO0..GPIO15 have LP pads.

use crate::regs::{
    LP_GPIO_COUNT, LP_GPIO_OUT_SEL_GPIO, LP_PAD_FUN_IE, LP_PAD_MUX_SEL, LP_PAD_RDE, LP_PAD_RUE,
    lp_gpio, lp_io_mux,
};

/// One LP GPIO pin driven as a push-pull output.
pub struct LpOutput {
    pin: u8,
    high: bool,
}

impl LpOutput {
    /// Configure LP GPIO `pin` as an output, starting low.
    ///
    /// # Panics
    ///
    /// Panics when `pin` is not one of GPIO0..GPIO15.
    pub fn new(pin: u8) -> Self {
        let index = pin as usize;
        assert!(index < LP_GPIO_COUNT, "LP GPIO only has pins 0..=15");

        let gpio = lp_gpio();
        let iomux = lp_io_mux();
        gpio.clk_en.set(1);
        iomux.clk_en.set(1);

        // Pad: LP GPIO function, push-pull, no pulls, output so no input enable.
        iomux.pad[index].modify(|v| {
            (v & !(LP_PAD_RDE | LP_PAD_RUE | LP_PAD_MUX_SEL | LP_PAD_FUN_IE)) | LP_PAD_MUX_SEL
        });

        // Matrix: simple GPIO output with the enable bit as output enable.
        gpio.func_out_sel[index].write((LP_GPIO_OUT_SEL_GPIO << 3) | (1 << 1));

        gpio.out_w1tc.write(1 << index);
        gpio.enable_w1ts.write(1 << index);

        Self { pin, high: false }
    }

    /// Drive the pin high.
    pub fn set_high(&mut self) {
        lp_gpio().out_w1ts.write(1 << self.pin);
        self.high = true;
    }

    /// Drive the pin low.
    pub fn set_low(&mut self) {
        lp_gpio().out_w1tc.write(1 << self.pin);
        self.high = false;
    }

    /// Whether the pin is currently driven high.
    pub fn is_high(&self) -> bool {
        self.high
    }

    /// Flip the output level.
    pub fn toggle(&mut self) {
        if self.high {
            self.set_low();
        } else {
            self.set_high();
        }
    }
}
