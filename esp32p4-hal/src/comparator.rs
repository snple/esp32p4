//! The two analogue voltage comparators (`ANACOM`).
//!
//! Each comparator watches a pair of special pads and drives one bit from the
//! comparison: high when the main voltage is above the reference, low when it is
//! below. The pair is fixed in silicon (reference manual's pad table):
//!
//! | Comparator | Main (PAD0) | Reference (PAD1) |
//! |------------|-------------|------------------|
//! | [`Comparator0`] | GPIO51 | GPIO52 |
//! | [`Comparator1`] | GPIO53 | GPIO54 |
//!
//! # The reference
//!
//! [`set_internal_reference`](Comparator0::set_internal_reference) picks a ladder
//! inside the chip: `steps × 0.1 × VDD_IO`, up to `0.7 × VDD_IO`, so at 3.3 V the
//! eight settings are roughly 0.33 V apart. The reference pad is then unused.
//! [`set_external_reference`](Comparator0::set_external_reference) takes the
//! voltage on the reference pad instead, and that pad's digital function has to
//! be off — [`pads`](Comparator0::pads) gives the numbers, and
//! [`Pin::init_pad`](crate::gpio::Pin::init_pad) puts a pad back into the
//! floating state the analogue path wants.
//!
//! # Reading the result
//!
//! The comparison itself is not in a register: the two *edges* are, in
//! `GPIO.INT_RAW`'s `COMPn_POS_INT_RAW` / `COMPn_NEG_INT_RAW`. They latch when
//! `COMP_OUT` rises or falls, whatever the interrupt mask says, so polling them
//! answers "which way did it go" without arming an interrupt. The third bit,
//! `COMPn_ALL_INT_RAW` ([`changed`](Comparator0::changed)), is the one that holds
//! on either edge and is what the GPIO interrupt matrix feeds on.
//!
//! Those latches live in the GPIO block, which [`Pins`] owns, so the types borrow
//! it — that is also what makes "the GPIO clock is on" a precondition the
//! compiler checks.
//!
//! # Power
//!
//! The comparator is enabled by [`enable`](Comparator0::enable)
//! (`LP_SYS.PAD_COMPn.XPD_COMP`) and the blocks it needs are in the always-on
//! domain, so setting it up once is enough — but an enabled comparator draws
//! current for as long as it is up, so [`disable`](Comparator0::disable) it when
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
//!
//! ```ignore
//! let comparator = Comparator0::new(&pins);
//! comparator.set_internal_reference(5);   // 0.5 × VDD_IO
//! comparator.enable();
//! if comparator.changed() {
//!     let edges = comparator.edges();
//!     comparator.clear();
//! }
//! ```

use esp32p4_pac::{gpio, lp_sys, LP_SYS};
use pastey::paste;

use crate::gpio::Pins;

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

/// Generates one comparator type.
///
/// Both comparators are the same hardware in two sets of fields: `PAD_COMPn` and
/// the `COMPn_*` latches. The names are spelled out per instance here rather
/// than picked at run time, so a call site cannot reach the other comparator's
/// registers by passing the wrong number.
macro_rules! impl_comparator {
    ($Name:ident, $n:literal, $main:literal, $reference:literal, $doc:literal) => {
        paste! {
            #[doc = $doc]
            pub struct $Name<'a> {
                gpio: &'a gpio::RegisterBlock,
            }

            impl<'a> $Name<'a> {
                /// Number of the comparator, `0` or `1`.
                pub const NUM: u8 = $n;

                /// Takes a handle to the comparator.
                ///
                /// `pins` is borrowed rather than taken: the transition flags the
                /// driver reads live in the GPIO block [`Pins`] owns, and
                /// borrowing it first is what guarantees that block is clocked.
                #[inline]
                pub fn new(pins: &'a Pins) -> Self {
                    Self { gpio: pins.regs() }
                }

                /// The two pads of this comparator: main first, reference second.
                #[inline]
                pub const fn pads() -> (u32, u32) {
                    ($main, $reference)
                }

                /// Powers the comparator up.
                #[inline]
                pub fn enable(&self) {
                    self.lp().[<pad_comp $n>].[<set_xpd_comp $n>]();
                }

                /// Powers the comparator down.
                #[inline]
                pub fn disable(&self) {
                    self.lp().[<pad_comp $n>].[<clr_xpd_comp $n>]();
                }

                /// Whether the comparator is powered.
                #[inline]
                pub fn is_enabled(&self) -> bool {
                    self.lp().[<pad_comp $n>].[<xpd_comp $n>]()
                }

                /// Compares against the internal ladder instead of the reference pad.
                ///
                /// `steps` is `0..=7`, one step being `0.1 × VDD_IO` — at 3.3 V,
                /// 0.33 V per step, 2.31 V at the top.
                ///
                /// # Panics
                ///
                /// Panics when `steps > 7`; the field is three bits wide and a
                /// value that silently wrapped would compare against a voltage
                /// nobody asked for.
                pub fn set_internal_reference(&self, steps: u8) {
                    assert!(steps <= 7, "the comparator's reference ladder has 8 steps");
                    let comp = &self.lp().[<pad_comp $n>];
                    comp.[<clr_mode_comp $n>]();
                    comp.[<write_dref_comp $n>](steps as u32);
                }

                /// Compares against the voltage on the reference pad.
                ///
                /// The pad has to be left to the analogue path — no input
                /// buffer, no output driver, no pulls.
                #[inline]
                pub fn set_external_reference(&self) {
                    self.lp().[<pad_comp $n>].[<set_mode_comp $n>]();
                }

                /// The internal reference the comparator is set to, if it is in
                /// that mode.
                #[inline]
                pub fn internal_reference(&self) -> Option<u8> {
                    let comp = &self.lp().[<pad_comp $n>];
                    if comp.[<mode_comp $n>]() {
                        None
                    } else {
                        Some(comp.[<dref_comp $n>]() as u8)
                    }
                }

                /// The edges `COMP_OUT` has taken since the last
                /// [`clear`](Self::clear).
                #[inline]
                pub fn edges(&self) -> Edges {
                    Edges {
                        rising: self.gpio.int_raw.[<comp $n _pos_int_raw>](),
                        falling: self.gpio.int_raw.[<comp $n _neg_int_raw>](),
                    }
                }

                /// Whether `COMP_OUT` has moved at all since the last
                /// [`clear`](Self::clear).
                ///
                /// The bit that latches on either edge; it is the one to poll
                /// when the direction does not matter.
                #[inline]
                pub fn changed(&self) -> bool {
                    self.gpio.int_raw.[<comp $n _all_int_raw>]()
                }

                /// Drops the latched edges, the "either edge" bit included.
                pub fn clear(&self) {
                    let clr = &self.gpio.int_clr;
                    clr.[<trigger_comp $n _all_int_clr>]();
                    clr.[<trigger_comp $n _pos_int_clr>]();
                    clr.[<trigger_comp $n _neg_int_clr>]();
                }

                /// Unmasks or masks the comparator's three interrupt sources.
                ///
                /// The latches are readable either way, but this is what lets the
                /// GPIO interrupt matrix act on them (`GPIO_PAD_COMP_INT`).
                pub fn set_interrupt_enabled(&self, enabled: bool) {
                    let ena = &self.gpio.int_ena;
                    if enabled {
                        ena.[<set_comp $n _all_int_ena>]();
                        ena.[<set_comp $n _pos_int_ena>]();
                        ena.[<set_comp $n _neg_int_ena>]();
                    } else {
                        ena.[<clr_comp $n _all_int_ena>]();
                        ena.[<clr_comp $n _pos_int_ena>]();
                        ena.[<clr_comp $n _neg_int_ena>]();
                    }
                }

                /// `PAD_COMPn` lives in the always-on domain and is never handed
                /// out as a peripheral of its own, so this reads it directly —
                /// the same thing [`Pin`](crate::gpio::Pin) does with `GPIO`.
                #[inline(always)]
                fn lp(&self) -> &'static lp_sys::RegisterBlock {
                    // SAFETY: `LP_SYS` is a fixed register block in the
                    // always-on domain; this only touches the comparator's own
                    // fields.
                    unsafe { &*LP_SYS::PTR }
                }
            }
        }
    };
}

impl_comparator!(
    Comparator0,
    0,
    51,
    52,
    "Analogue voltage comparator 0: GPIO51 against GPIO52 or the internal ladder."
);
impl_comparator!(
    Comparator1,
    1,
    53,
    54,
    "Analogue voltage comparator 1: GPIO53 against GPIO54 or the internal ladder."
);
