//! Coarse busy-wait delay for the LP core.
//!
//! The LP core has no cycle counter of its own, and the LP timer is a shared
//! peripheral the HP core normally owns. For blink-style loops a calibrated
//! spin is enough: a `spin_loop` iteration is a handful of cycles on the
//! 2-stage in-order LP pipeline.

/// A busy-wait loop calibrated in iterations per microsecond.
#[derive(Clone, Copy)]
pub struct Delay {
    loops_per_us: u32,
}

impl Delay {
    /// Build a delay from a measured iteration count per microsecond.
    pub const fn new(loops_per_us: u32) -> Self {
        Self { loops_per_us }
    }

    /// Rough calibration for the LP core at 40 MHz.
    ///
    /// Three cycles per `spin_loop` iteration puts 1 µs at about 13 iterations.
    /// Treat this as a starting point, not a timing reference.
    pub const fn approximate_40mhz() -> Self {
        Self::new(13)
    }

    /// Wait approximately `us` microseconds.
    #[inline(never)]
    pub fn delay_us(&self, us: u32) {
        let mut left = us.saturating_mul(self.loops_per_us);
        while left != 0 {
            core::hint::spin_loop();
            left -= 1;
        }
    }

    /// Wait approximately `ms` milliseconds.
    pub fn delay_ms(&self, ms: u32) {
        self.delay_us(ms.saturating_mul(1_000));
    }
}

impl Default for Delay {
    fn default() -> Self {
        Self::approximate_40mhz()
    }
}
