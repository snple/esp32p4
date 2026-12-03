//! The two analogue voltage comparators (`ANACOM`).
//!
//! Each comparator watches a pair of special pads and drives one bit from the
//! comparison: high when the main voltage is above the reference, low when it is
//! below. The pair is fixed in silicon (reference manual's pad table):
//!
//! | Comparator | Main (PAD0) | Reference (PAD1) |
//! |------------|-------------|------------------|
//! | [`Comparator::ZERO`] | GPIO51 | GPIO52 |
//! | [`Comparator::ONE`]  | GPIO53 | GPIO54 |
//!
//! # The reference
//!
//! [`set_internal_reference`](Comparator::set_internal_reference) picks a ladder
//! inside the chip: `steps × 0.1 × VDD_IO`, up to `0.7 × VDD_IO`, so at 3.3 V the
//! eight settings are roughly 0.33 V apart. The reference pad is then unused.
//! [`set_external_reference`](Comparator::set_external_reference) takes the
//! voltage on the reference pad instead, and that pad's digital function has to
//! be off — [`Comparator::pads`] gives the numbers, and
//! [`Pin::init_pad`](crate::gpio::Pin::init_pad) puts a pad back into the
//! floating state the analogue path wants.
//!
//! # Reading the result
//!
//! The comparison itself is not in a register: the two *edges* are, in
//! `GPIO.INT_RAW`'s `COMP0_POS_INT_RAW` / `COMP0_NEG_INT_RAW` (and the `1`
//! twins). They latch when `COMP_OUT` rises or falls, whatever the interrupt
//! mask says, so polling them answers "which way did it go" without arming an
//! interrupt. [`edges`](Comparator::edges) reads them and
//! [`clear`](Comparator::clear) drops them; the same bits can raise
//! `GPIO_PAD_COMP_INT` through the GPIO interrupt matrix.
//!
//! # Power
//!
//! The comparator is enabled by [`enable`](Comparator::enable)
//! (`LP_SYS.PAD_COMPn.XPD_COMP`) and the blocks it needs are in the always-on
//! domain, so setting it up once is enough — but an enabled comparator draws
//! current for as long as it is up, so [`disable`](Comparator::disable) it when
//! the answer is not needed.
//!
//! # What is verified
//!
//! The configuration is: on the board every field of `PAD_COMP0` writes and
//! reads back, all eight reference steps included (example `comparator`). The
//! comparison is *not*: it needs two voltages on GPIO51–54, and on this board
//! those four pads belong to the Ethernet PHY, so the only stimulus available —
//! driving one pad from the GPIO output — is neither what the reference manual
//! asks for nor a stable one. The example keeps a live display of the edge
//! latches for a board that has a divider on the pad.

use esp32p4_pac::{GPIO, LP_SYS};

/// Which comparator, and the two pads it watches.
///
/// The register block keeps the two in separate registers, so an index is the
/// only thing the driver needs to carry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Comparator {
    index: usize,
}

impl Comparator {
    /// `ANACOM0`: main voltage on GPIO51, reference on GPIO52.
    pub const ZERO: Self = Self { index: 0 };
    /// `ANACOM1`: main voltage on GPIO53, reference on GPIO54.
    pub const ONE: Self = Self { index: 1 };

    /// The two pads of this comparator: main first, reference second.
    pub const fn pads(self) -> (u32, u32) {
        match self.index {
            0 => (51, 52),
            _ => (53, 54),
        }
    }

    /// Powers the comparator up.
    pub fn enable(&self) {
        let regs = self.regs();
        if self.index == 0 {
            regs.pad_comp0.set_xpd_comp0();
        } else {
            regs.pad_comp1.set_xpd_comp1();
        }
    }

    /// Powers the comparator down.
    pub fn disable(&self) {
        let regs = self.regs();
        if self.index == 0 {
            regs.pad_comp0.clr_xpd_comp0();
        } else {
            regs.pad_comp1.clr_xpd_comp1();
        }
    }

    /// Compares against the internal ladder instead of the reference pad.
    ///
    /// `steps` is `0..=7`, one step being `0.1 × VDD_IO` — at 3.3 V, 0.33 V per
    /// step, 2.31 V at the top.
    ///
    /// # Panics
    ///
    /// Panics when `steps > 7`; the field is three bits wide and a value that
    /// silently wrapped would compare against a voltage nobody asked for.
    pub fn set_internal_reference(&self, steps: u8) {
        assert!(steps <= 7, "the comparator's reference ladder has 8 steps");
        match self.index {
            0 => {
                self.regs().pad_comp0.clr_mode_comp0();
                self.regs().pad_comp0.write_dref_comp0(steps as u32);
            }
            _ => {
                self.regs().pad_comp1.clr_mode_comp1();
                self.regs().pad_comp1.write_dref_comp1(steps as u32);
            }
        }
    }

    /// Compares against the voltage on the reference pad.
    ///
    /// The pad has to be left to the analogue path — no input buffer, no
    /// output driver, no pulls.
    pub fn set_external_reference(&self) {
        match self.index {
            0 => self.regs().pad_comp0.set_mode_comp0(),
            _ => self.regs().pad_comp1.set_mode_comp1(),
        }
    }

    /// The internal reference the comparator is set to, if it is in that mode.
    pub fn internal_reference(&self) -> Option<u8> {
        let (external, steps) = match self.index {
            0 => (
                self.regs().pad_comp0.mode_comp0(),
                self.regs().pad_comp0.dref_comp0(),
            ),
            _ => (
                self.regs().pad_comp1.mode_comp1(),
                self.regs().pad_comp1.dref_comp1(),
            ),
        };
        if external { None } else { Some(steps as u8) }
    }

    /// Whether the comparator is powered.
    pub fn is_enabled(&self) -> bool {
        match self.index {
            0 => self.regs().pad_comp0.xpd_comp0(),
            _ => self.regs().pad_comp1.xpd_comp1(),
        }
    }

    /// The edges `COMP_OUT` has taken since the last [`clear`](Self::clear).
    pub fn edges(&self) -> Edges {
        let gpio = self.gpio();
        let (rising, falling) = match self.index {
            0 => (
                gpio.int_raw.comp0_pos_int_raw(),
                gpio.int_raw.comp0_neg_int_raw(),
            ),
            _ => (
                gpio.int_raw.comp1_pos_int_raw(),
                gpio.int_raw.comp1_neg_int_raw(),
            ),
        };
        Edges { rising, falling }
    }

    /// Drops the latched edges, the "either edge" bit included.
    pub fn clear(&self) {
        let gpio = self.gpio();
        match self.index {
            0 => {
                gpio.int_clr.trigger_comp0_all_int_clr();
                gpio.int_clr.trigger_comp0_pos_int_clr();
                gpio.int_clr.trigger_comp0_neg_int_clr();
            }
            _ => {
                gpio.int_clr.trigger_comp1_all_int_clr();
                gpio.int_clr.trigger_comp1_pos_int_clr();
                gpio.int_clr.trigger_comp1_neg_int_clr();
            }
        }
    }

    /// Whether `COMP_OUT` has moved at all since the last [`clear`](Self::clear).
    ///
    /// The bit that latches on either edge; it is the one to poll when the
    /// direction does not matter.
    pub fn changed(&self) -> bool {
        let gpio = self.gpio();
        match self.index {
            0 => gpio.int_raw.comp0_all_int_raw(),
            _ => gpio.int_raw.comp1_all_int_raw(),
        }
    }

    /// Unmasks or masks the comparator's three interrupt sources.
    ///
    /// The latches are readable either way, but this is what lets the GPIO
    /// interrupt matrix act on them (`GPIO_PAD_COMP_INT`).
    pub fn set_interrupt_enabled(&self, enabled: bool) {
        let gpio = self.gpio();
        match (self.index, enabled) {
            (0, true) => {
                gpio.int_ena.set_comp0_all_int_ena();
                gpio.int_ena.set_comp0_pos_int_ena();
                gpio.int_ena.set_comp0_neg_int_ena();
            }
            (0, false) => {
                gpio.int_ena.clr_comp0_all_int_ena();
                gpio.int_ena.clr_comp0_pos_int_ena();
                gpio.int_ena.clr_comp0_neg_int_ena();
            }
            (_, true) => {
                gpio.int_ena.set_comp1_all_int_ena();
                gpio.int_ena.set_comp1_pos_int_ena();
                gpio.int_ena.set_comp1_neg_int_ena();
            }
            (_, false) => {
                gpio.int_ena.clr_comp1_all_int_ena();
                gpio.int_ena.clr_comp1_pos_int_ena();
                gpio.int_ena.clr_comp1_neg_int_ena();
            }
        }
    }

    // SAFETY for both: `PAD_COMPn` lives in the always-on `LP_SYS` block and the
    // flags in `GPIO`, which `Pins::init()` owns; a register-block pointer is
    // all either handle carries, and this only touches the comparator's own
    // fields and latches.

    #[inline(always)]
    fn regs(&self) -> &'static esp32p4_pac::lp_sys::RegisterBlock {
        unsafe { &*LP_SYS::PTR }
    }

    #[inline(always)]
    fn gpio(&self) -> &'static esp32p4_pac::gpio::RegisterBlock {
        unsafe { &*GPIO::PTR }
    }
}

/// Which way `COMP_OUT` has moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Edges {
    /// The main voltage went above the reference.
    pub rising: bool,
    /// The main voltage went below the reference.
    pub falling: bool,
}

impl Edges {
    /// Whether nothing moved.
    #[inline]
    pub fn is_empty(self) -> bool {
        !self.rising && !self.falling
    }
}
