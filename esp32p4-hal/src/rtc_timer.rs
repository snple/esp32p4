//! RTC timer (TRM chapter 20).
//!
//! A 48-bit counter in the always-on domain, counting `LP_SLOW_CLK` and going on
//! through a light sleep, a deep sleep and every reset except a power-on reset of
//! the LP system. It is the only time base that survives a sleep, which is why
//! the PMU wakes from it: [`Pmu`](crate::pmu::Pmu) owns one of these and arms its
//! comparators through this driver.
//!
//! The block gives four things:
//!
//! - [`RtcTimer::ticks`] — the count, latched by an `UPDATE` command into `BUF0`;
//! - two comparators, [`Alarm0`] and [`Alarm1`], each with its own target and its
//!   own interrupt line. They fire once and do *not* reload, so a periodic
//!   interrupt re-arms itself in the handler;
//! - an overflow flag for the 48-bit wrap (at 150 kHz that is once every 60
//!   years, so it is here for completeness);
//! - timestamp logging: the hardware can snapshot the count when the HP system
//!   resets, when the CPU enters or leaves stall, and when the crystal is powered
//!   up or down. The last two triggers stay readable, as `BUF0` and `BUF1`.
//!
//! # Two interrupt lines, not two sources
//!
//! `CMP0` and the overflow share `LP_TIMER_REG_0_INTR`; `CMP1` and the LP-side
//! overflow share `LP_TIMER_REG_1_INTR`. Both are in the interrupt matrix as
//! `Interrupt::LP_TIMER0` and `Interrupt::LP_TIMER1`, so
//! [`Alarm0::claim_interrupt`] routes one line per comparator and acknowledges
//! *every* source on that line in the shim — a handler cannot tell a comparator
//! match from an overflow, and with 48 bits it will never need to.
//!
//! # The count is not microseconds
//!
//! `LP_SLOW_CLK` is a 136 kHz RC oscillator on this board by default, measured
//! 16% low, and it can be fed from `XTAL32K` or the LP RC instead. Converting to
//! time needs the frequency the timer really runs at:
//! [`ClockTree::lp_slow_timer_hz`](crate::clock::ClockTree::lp_slow_timer_hz)
//! returns the measured value once
//! [`ClockTree::calibrate_lp_slow`](crate::clock::ClockTree::calibrate_lp_slow)
//! has run, and the nominal one before that.
//!
//! # What the board said
//!
//! The `rtc_timer` example checks the count against the machine timer (0% over
//! 100 ms once `calibrate_lp_slow` has run), 100 consecutive monotonic reads, both
//! comparators at 250 ms, two targets at 150/450 ms armed at once, the two-slot
//! log, `disarm` and the overflow flag: all pass. One read costs 200-350 us,
//! because it waits a whole `LP_SLOW_CLK` cycle for the snapshot.
//!
//! The interrupt path is written but unverified: on this board any external
//! interrupt stops the core inside the trap entry. `docs/boot.md` records what was
//! ruled out.
//!
//! # Ownership
//!
//! [`RtcTimer`] is the only owner of the block. Its two comparators are named
//! after the registers they drive and each holds a handle to the same
//! peripheral, the shape [`crate::systimer`] uses:
//!
//! | Type | Hardware | Field |
//! |------|----------|-------|
//! | [`Alarm0`] | comparator 0, on `LP_TIMER_REG_0_INTR` | [`alarm0`](RtcTimer::alarm0) |
//! | [`Alarm1`] | comparator 1, on `LP_TIMER_REG_1_INTR` | [`alarm1`](RtcTimer::alarm1) |
//!
//! Every method of an alarm takes `&self`, and `unsafe { Alarm0::steal() }`
//! hands the same register access to an interrupt handler. As in `systimer`, a
//! stolen copy never claims a CPU line - that belongs to the owner.
//!
//! # Example
//!
//! ```ignore
//! let rtc = RtcTimer::init(dp.LP_TIMER, &dp.LP_AON_CLKRST);
//! let hz = clocks.lp_slow_timer_hz();
//! rtc.alarm0.arm_after(RtcTimer::micros_to_ticks(500_000, hz));
//! while !rtc.alarm0.pending() {}
//! rtc.alarm0.clear();
//! ```

use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

use esp32p4_pac::lp_timer::{Date, IntClr, IntEna, IntRaw, LpIntClr, LpIntEna, LpIntRaw, Update};
use esp32p4_pac::{LP_TIMER, lp_aon_clkrst};

use crate::Steal;
use crate::interrupt::{
    self, CORES, CpuInterrupt, HandlerSlot, Interrupt, InterruptHandler, Level, Mutex,
};

/// The 48-bit counter's mask, which is also what the target registers hold.
pub const MAX_TICKS: u64 = (1 << 48) - 1;

/// `TARx_HIGH`'s payload: the high 16 bits of the target.
const TAR_HIGH_MASK: u32 = 0xffff;

/// `TARx_HIGH.TAR_ENx`: arms the comparator. It is write-one-to-act, so reading
/// the register back does not tell whether the comparator is armed.
const TAR_EN: u32 = 1 << 31;

/// An event the timer can timestamp.
///
/// These are bit positions of `UPDATE`; [`RtcTimer::log_event`] takes them as a
/// value rather than an enum so turning one on does not need a run-time branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Event(u32);

impl Event {
    /// The HP system resets.
    pub const SYSTEM_RESET: Self = Self(Update::MAIN_TIMER_SYS_RST);
    /// The CPU enters or leaves the stall state.
    pub const CPU_STALL: Self = Self(Update::MAIN_TIMER_SYS_STALL);
    /// The crystal is powered up or down.
    pub const CRYSTAL: Self = Self(Update::MAIN_TIMER_XTAL_OFF);

    /// The `UPDATE` bit this event sets.
    #[inline]
    pub const fn bits(self) -> u32 {
        self.0
    }
}

/// `BUF0` as it stands, without asking for a new snapshot.
fn buf0(regs: &esp32p4_pac::lp_timer::RegisterBlock) -> u64 {
    let low = regs.main_buf0_low.read_bits();
    let high = regs.main_buf0_high.read_bits();
    (u64::from(high & TAR_HIGH_MASK) << 32) | u64::from(low)
}

/// `BUF1`, the snapshot before the current one.
fn buf1(regs: &esp32p4_pac::lp_timer::RegisterBlock) -> u64 {
    let low = regs.main_buf1_low.read_bits();
    let high = regs.main_buf1_high.read_bits();
    (u64::from(high & TAR_HIGH_MASK) << 32) | u64::from(low)
}

/// Asks the hardware to latch the count into `BUF0` and returns it.
///
/// `UPDATE` is a command that crosses into the always-on domain: `BUF0` moves
/// about one `LP_SLOW_CLK` cycle later, 8.8 us on this board - orders of
/// magnitude longer than any plausible wait in CPU cycles. The trigger is also
/// write-one-to-act and writing 1 twice in a row does not produce a second
/// snapshot, so the bit is cleared first.
///
/// The count always advances between two triggers, so waiting for `BUF0` to
/// change is how the new snapshot is recognised. The bound covers a stopped
/// clock.
fn snapshot(regs: &esp32p4_pac::lp_timer::RegisterBlock) -> u64 {
    let before = buf0(regs);
    regs.update.write_bits(0);
    // The two writes need a bus cycle between them or the second is swallowed.
    for _ in 0..128 {
        core::hint::spin_loop();
    }
    regs.update.write_bits(Update::MAIN_TIMER_UPDATE);

    for _ in 0..4_096 {
        let now = buf0(regs);
        if now != before {
            return now;
        }
        core::hint::spin_loop();
    }
    buf0(regs)
}

/// Generates one comparator view per instance, the way [`crate::systimer`] does.
///
/// The PAC names each comparator's registers after its instance (`tar0_low` vs
/// `tar1_low`, `int_clr` vs `lp_int_clr`), so every name is a macro argument and
/// nothing is matched at run time.
macro_rules! impl_alarm {
    (
        $(#[$attr:meta])*
        $Alarm:ident, $N:literal, $shim:ident, $slot:ident, $line:ident,
        $tar_low:ident, $tar_high:ident,
        $clr:ident, $clr_bit:path,
        $raw:ident, $raw_bit:path,
        $ena:ident, $ena_bit:path,
        $source:ident
    ) => {
        // One handler and one claimed line per core: the CLIC and the matrix are
        // per hart, so the same comparator may be wired up on both cores.
        static $slot: [HandlerSlot; CORES] = [const { HandlerSlot::new() }; CORES];
        static $line: [Mutex<RefCell<Option<InterruptHandler>>>; CORES] =
            [const { Mutex::new(RefCell::new(None)) }; CORES];

        /// Interrupt shim of this comparator: acknowledge its whole line, then
        /// call the user's handler.
        ///
        /// It clears the registers directly rather than through `$Alarm`, so a
        /// handler that forgets to acknowledge cannot leave the line asserted.
        fn $shim() {
            ISR_CALLS[$N].fetch_add(1, Ordering::Release);
            // SAFETY: the shim only runs while a `RtcTimer` holds this line, and
            // it touches nothing but the block's own flags.
            let regs = unsafe { &*LP_TIMER::PTR };
            regs.$clr.write_bits(u32::MAX);
            $slot[interrupt::hart() as usize].call();
        }

        $(#[$attr])*
        ///
        /// Holds a handle to the peripheral its [`RtcTimer`] owns, takes only
        /// `&self`, and never claims a CPU line - that belongs to the owner.
        pub struct $Alarm {
            timer: LP_TIMER,
        }

        impl $Alarm {
            const fn new() -> Self {
                // SAFETY: the `RtcTimer` that creates this comparator owns the
                // peripheral, so the HAL already has exclusive access. This is a
                // second handle, and a comparator only touches its own registers.
                Self {
                    timer: unsafe { LP_TIMER::steal() },
                }
            }

            /// Obtains a handle without ownership checks.
            ///
            /// # Safety
            ///
            /// A [`RtcTimer`] must exist and stay alive, and the copy must not be
            /// used to reconfigure the comparator behind its owner's back. This
            /// is how an interrupt handler reaches the registers.
            #[inline]
            pub unsafe fn steal() -> Steal<Self> {
                Steal(Self::new())
            }

            #[inline]
            fn regs(&self) -> &esp32p4_pac::lp_timer::RegisterBlock {
                &self.timer
            }

            /// Arms the comparator for an absolute count.
            ///
            /// It is disarmed while the target is written: a half-written 48-bit
            /// target that happens to match the running count would fire at once.
            /// A stale match flag is cleared afterwards for the same reason.
            pub fn set_target_ticks(&self, ticks: u64) {
                let regs = self.regs();
                let ticks = ticks & MAX_TICKS;
                regs.$tar_high.modify_bits(|v| v & !TAR_EN);
                regs.$tar_low.write_bits(ticks as u32);
                regs.$tar_high.write_bits((ticks >> 32) as u32 & TAR_HIGH_MASK);
                regs.$clr.write_bits($clr_bit);
                regs.$tar_high.modify_bits(|v| v | TAR_EN);
            }

            /// Arms the comparator `ticks` counts from now.
            pub fn arm_after(&self, ticks: u64) {
                self.set_target_ticks(snapshot(self.regs()).wrapping_add(ticks));
            }

            /// The count the comparator compares against.
            pub fn target_ticks(&self) -> u64 {
                let regs = self.regs();
                let low = regs.$tar_low.read_bits();
                let high = regs.$tar_high.read_bits() & TAR_HIGH_MASK;
                (u64::from(high) << 32) | u64::from(low)
            }

            /// Disarms the comparator and drops a match it already latched.
            pub fn disarm(&self) {
                let regs = self.regs();
                regs.$tar_high.modify_bits(|v| v & !TAR_EN);
                regs.$clr.write_bits($clr_bit);
            }

            /// Whether the comparator has matched since the last
            /// [`clear`](Self::clear).
            #[inline]
            pub fn pending(&self) -> bool {
                self.regs().$raw.read_bits() & $raw_bit != 0
            }

            /// Drops a match flag without disarming the comparator.
            #[inline]
            pub fn clear(&self) {
                self.regs().$clr.write_bits($clr_bit);
            }

            /// Whether the comparator's interrupt is unmasked.
            #[inline]
            pub fn interrupt_enabled(&self) -> bool {
                self.regs().$ena.read_bits() & $ena_bit != 0
            }

            /// Unmasks the comparator's interrupt on its line.
            #[inline]
            pub fn unmask_interrupt(&self) {
                self.regs().$ena.modify_bits(|v| v | $ena_bit);
            }

            /// Masks the comparator's interrupt and drops a pending request.
            #[inline]
            pub fn mask_interrupt(&self) {
                let regs = self.regs();
                regs.$ena.modify_bits(|v| v & !$ena_bit);
                regs.$clr.write_bits($clr_bit);
            }

            /// Routes the comparator to `line` on the calling core and runs
            /// `handler` when it fires.
            ///
            /// Takes the line the way [`interrupt::claim`] does, so it panics if
            /// another driver already owns it. The comparator still has to be
            /// armed, and interrupts enabled with
            /// [`interrupt::enable`](crate::interrupt::enable).
            pub fn claim_interrupt(&self, line: CpuInterrupt, level: Level, handler: fn()) {
                let core = interrupt::hart() as usize;
                interrupt::free(|cs| {
                    assert!(
                        $line[core].borrow(cs).borrow().is_none(),
                        "this comparator already has an interrupt handler on this core"
                    );
                });

                $slot[core].set(handler);
                // SAFETY: the shim acknowledges its own line and calls the slot
                // above; `claim` keeps any other driver off the line.
                let claimed = unsafe { interrupt::claim(Interrupt::$source, line, level, $shim) };
                claimed.enable();
                interrupt::free(|cs| *$line[core].borrow(cs).borrow_mut() = Some(claimed));
                self.clear();
                self.unmask_interrupt();
            }

            /// Masks the comparator's interrupt and gives its CPU line back.
            pub fn release_interrupt(&self) {
                let core = interrupt::hart() as usize;
                self.mask_interrupt();
                $slot[core].clear();
                // Dropping the handler unregisters the shim and frees the line.
                interrupt::free(|cs| drop($line[core].borrow(cs).borrow_mut().take()));
            }
        }
    };
}

impl_alarm! {
    /// Comparator 0, which also raises the wake-up the PMU watches for
    /// [`Wakeup::TIMER0`](crate::pmu::Wakeup::TIMER0).
    Alarm0, 0, alarm0_isr, ALARM0_HANDLER, ALARM0_LINE,
    tar0_low, tar0_high,
    int_clr, IntClr::SOC_WAKEUP_INT_CLR,
    int_raw, IntRaw::SOC_WAKEUP_INT_RAW,
    int_ena, IntEna::SOC_WAKEUP_INT_ENA,
    LP_TIMER0
}

impl_alarm! {
    /// Comparator 1, which also raises the wake-up the PMU watches for
    /// [`Wakeup::TIMER1`](crate::pmu::Wakeup::TIMER1).
    Alarm1, 1, alarm1_isr, ALARM1_HANDLER, ALARM1_LINE,
    tar1_low, tar1_high,
    lp_int_clr, LpIntClr::MAIN_TIMER_LP_INT_CLR,
    lp_int_raw, LpIntRaw::MAIN_TIMER_LP_INT_RAW,
    lp_int_ena, LpIntEna::MAIN_TIMER_LP_INT_ENA,
    LP_TIMER1
}

/// How many times each shim has run, for diagnostics.
static ISR_CALLS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// Number of times a comparator shim has run.
///
/// Diagnostic only: a handler that never runs and one that runs in a storm look
/// the same from the outside, and this tells them apart.
pub fn isr_calls() -> u32 {
    ISR_CALLS[0].load(Ordering::Acquire) + ISR_CALLS[1].load(Ordering::Acquire)
}

/// The RTC timer: the only owner of the block.
///
/// Obtain one with [`init`](Self::init), which opens the two clocks the block
/// needs and clears its flags. The count is read through [`ticks`](Self::ticks);
/// the comparators are [`alarm0`](Self::alarm0) and [`alarm1`](Self::alarm1).
pub struct RtcTimer {
    timer: LP_TIMER,
    /// Comparator 0.
    pub alarm0: Alarm0,
    /// Comparator 1.
    pub alarm1: Alarm1,
}

impl RtcTimer {
    /// Opens the LP bus clock and the block's own clock, then clears the
    /// interrupt flags the reset may have left.
    ///
    /// Both clocks are off after reset and nothing else switches them on: the
    /// block sits behind `LP_AON_CLKRST.LP_CLK_PO_EN`'s bus and slow/always-on
    /// gates, and its own `DATE.CLK_EN`. Without them every read comes back zero.
    ///
    /// `aon` is the LP always-on clock controller's register block: a
    /// `&LP_AON_CLKRST` dereferences into this parameter.
    pub fn init(timer: LP_TIMER, aon: &lp_aon_clkrst::RegisterBlock) -> Self {
        aon.lp_aonclkrst_lp_clk_po_en.modify_bits(|v| {
            v | lp_aon_clkrst::LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_LP_BUS_OEN
                | lp_aon_clkrst::LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_AON_SLOW_OEN
                | lp_aon_clkrst::LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_AON_FAST_OEN
                | lp_aon_clkrst::LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_SLOW_OEN
                | lp_aon_clkrst::LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_FAST_OEN
        });
        timer.date.modify_bits(|v| v | Date::CLK_EN);

        let this = Self {
            timer,
            alarm0: Alarm0::new(),
            alarm1: Alarm1::new(),
        };
        this.clear_interrupts();
        this
    }

    /// Obtains a handle without ownership checks.
    ///
    /// # Safety
    ///
    /// [`init`](Self::init) must have run, and no other handle may be used at the
    /// same time.
    #[inline]
    pub unsafe fn steal() -> Steal<Self> {
        Steal(Self {
            timer: unsafe { LP_TIMER::steal() },
            alarm0: Alarm0::new(),
            alarm1: Alarm1::new(),
        })
    }

    /// The register block.
    #[inline]
    pub fn regs(&self) -> &esp32p4_pac::lp_timer::RegisterBlock {
        &self.timer
    }

    /// Gives the peripheral back.
    #[inline]
    pub fn release(self) -> LP_TIMER {
        self.timer
    }

    /// The current count.
    ///
    /// `BUF0` only moves when `UPDATE` is written, so this latches a snapshot
    /// first; both halves come from the same snapshot, which is what makes the
    /// 48-bit value consistent across the 32-bit bus. It costs about one
    /// `LP_SLOW_CLK` cycle (8.8 us here), not a few instruction times.
    #[inline]
    pub fn ticks(&self) -> u64 {
        snapshot(&self.timer)
    }

    /// A count converted to microseconds, rounded down.
    ///
    /// `hz` is the real `LP_SLOW_CLK` frequency - see
    /// [`ClockTree::lp_slow_timer_hz`](crate::clock::ClockTree::lp_slow_timer_hz).
    pub fn ticks_to_micros(ticks: u64, hz: u32) -> u64 {
        assert!(hz > 0, "LP_SLOW_CLK is not running");
        (u128::from(ticks) * 1_000_000 / u128::from(hz)).min(u128::from(u64::MAX)) as u64
    }

    /// Microseconds converted to a count, rounded down.
    pub fn micros_to_ticks(micros: u64, hz: u32) -> u64 {
        assert!(hz > 0, "LP_SLOW_CLK is not running");
        (u128::from(micros) * u128::from(hz) / 1_000_000).min(u128::from(MAX_TICKS)) as u64
    }

    /// Turns timestamp logging on or off for `event`.
    pub fn log_event(&self, event: Event, enable: bool) {
        if enable {
            self.timer.update.modify_bits(|v| v | event.bits());
        } else {
            self.timer.update.modify_bits(|v| v & !event.bits());
        }
    }

    /// Logs the current count into `BUF0`, the way a hardware trigger would.
    pub fn trigger_log(&self) {
        let _ = snapshot(&self.timer);
    }

    /// The last two logged counts: `(BUF0, BUF1)`, newest first.
    ///
    /// `BUF0` holds the most recent trigger and `BUF1` the one before it; a new
    /// trigger moves `BUF0` into `BUF1`. Both are 0 until something has logged.
    pub fn logged(&self) -> (u64, u64) {
        (buf0(&self.timer), buf1(&self.timer))
    }

    /// Whether the 48-bit counter has wrapped since the last clear.
    #[inline]
    pub fn overflowed(&self) -> bool {
        self.timer.int_raw.read_bits() & IntRaw::OVERFLOW_RAW != 0
    }

    /// Drops the overflow flag.
    #[inline]
    pub fn clear_overflow(&self) {
        self.timer.int_clr.write_bits(IntClr::OVERFLOW_CLR);
    }

    /// Drops every flag on both interrupt lines.
    pub fn clear_interrupts(&self) {
        self.timer.int_clr.write_bits(u32::MAX);
        self.timer.lp_int_clr.write_bits(u32::MAX);
    }
}
