//! Low-power management (`PMU`): sleep modes, power domains and wake-up
//! sources.
//!
//! The chip has a power management unit that drives three hardware states —
//! `HP_ACTIVE`, `HP_SLEEP` and `LP_SLEEP` — and a state machine that switches
//! between them on a sleep request. Software describes what each state should
//! do (which power domains are on, which clocks are gated, how long the
//! regulators may take) and then raises the request; the state machine takes
//! the chip through the switch and back out again when a wake-up source fires.
//!
//! # Light sleep
//!
//! [`Pmu::light_sleep`] switches to `HP_SLEEP` with no power domain turned off:
//! the CPU, the memories and the peripherals keep their state, only their
//! clocks stop. The call returns when a wake-up source fires, so the caller
//! continues exactly where it left off — which is what makes this the useful
//! idle mode for a device that lives on a battery.
//!
//! `HP_SLEEP` is entered with `DIG_CPU_STALL` set and the system clock gated, so
//! the whole core stops: the second HP core stops too, and no interrupt runs
//! until the PMU is back in `HP_ACTIVE`. The entry sequence therefore runs from
//! RAM ([`ramfunc`]) — from the store that raises the request to the one that
//! clears the pad sleep select, no instruction may be fetched from flash.
//!
//! # Wake-up sources
//!
//! [`Wakeup`] is a bitmask that mirrors the hardware: the same bits select a
//! source in `PMU_SLP_WAKEUP_CNTL2` and report it in `PMU_SLP_WAKEUP_STATUS0`,
//! so what a sleep returns can be compared with what was armed. This driver
//! sets up every source that needs nothing but the PMU and the pads themselves:
//!
//! - [`Wakeup::TIMER0`] — `RTC_TIMER` comparator 0. [`Pmu::wakeup_timer`] arms
//!   it from a duration and [`Pmu::wakeup_timer_ticks`] from raw ticks.
//! - [`Wakeup::EXT_IO`] — LP pins 0–15, a level comparator in the always-on
//!   domain. [`Pmu::wakeup_pins`] arms them; the pads themselves are
//!   `esp32p4-lp`'s `LpPin`, which has to put them into input mode first.
//! - [`Wakeup::LP_GPIO`] — the LP GPIO block's own per-pad edge/level detector.
//!   [`Pmu::wakeup_lp_gpio`] arms it; this is the deep-sleep source that accepts
//!   edges.
//! - [`Wakeup::HP_GPIO`] — the HP GPIO block's per-pad level detector.
//!   [`Pmu::wakeup_gpio`] arms it, and it only reaches a light sleep: with the
//!   HP domain powered down there is nothing left to compare.
//!
//! The other sources (HP UART, LP UART, USB, SDIO, touch, LP core) need their
//! own peripheral armed as well. They are listed so a cause can be decoded, and
//! so a caller can add the missing piece itself; a sleep that enables only those
//! never wakes up.
//!
//! # Example
//!
//! ```ignore
//! let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);
//!
//! loop {
//!     pmu.wakeup_timer(1_000_000);            // one second, in microseconds
//!     let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new());
//!     assert!(cause.contains(Wakeup::TIMER0));
//! }
//! ```
//!
//! The example below the driver — `light_sleep` — is what the status section is
//! measured with.
//!
//! # Scope
//!
//! Light sleep keeps every power domain on, so nothing has to be saved or
//! restored. Powering `PD_TOP` down (`Light-sleep1`/`Light-sleep2` in the
//! reference manual) needs the retention DMA to move registers into LP SRAM and
//! is not implemented here. Deep sleep ([`Pmu::deep_sleep`]) cuts the HP domain
//! and is meant to let a wake restart the chip, so it needs no retention
//! either — it does not come back yet, see the status section.
//!
//! # Status
//!
//! Light sleep works on the ESP32-P4 v3.2 board: a 100 ms timed sleep comes
//! back with `RTC_TIMER` comparator 0 as the cause, repeatedly, and with the
//! crystal and PLLs powered down as well as with them left up. Three things the
//! state machine needs are easy to get wrong, and each of them on its own is
//! enough to leave the core stopped:
//!
//! 1. **`PMU_SLP_WAKEUP_CNTL1.SLP_REJECT_EN` has to be set**, even though
//!    nothing is allowed to refuse the sleep. With it clear the machine still
//!    enters `HP_SLEEP` — the core stops, the low-power domain keeps running,
//!    the watchdog still resets the chip — but no wake-up source is sampled at
//!    all: `PMU_INT_RAW`'s wake-up bit never sets. ESP-IDF writes this bit
//!    unconditionally in `pmu_ll_hp_set_reject_enable`.
//! 2. **The state the machine returns to has to be programmed.**
//!    `PMU_HP_ACTIVE` comes out of reset with `ICG_SYS_CLOCK_EN` clear (that is
//!    `ROOT_CLK` disabled), the PLLs powered down, the bias generator off and
//!    the DC-DC feedback path in LDO mode; the bootloader leaves them that way.
//!    A wake applies that configuration again, so it has to describe the state
//!    the chip actually runs in. [`Pmu::init`] writes it.
//! 3. **The way out has an order.** The sleep powers the analog bus master and
//!    the PLLs down, and the PLL dividers live behind that bus, so the master
//!    comes back first, then the system and CPU PLLs are reprogrammed and
//!    recalibrated, and only then is `ROOT_CLK` switched onto the CPU's PLL.
//!    The CPU itself has to run from the crystal before the request goes out,
//!    for the same reason in reverse.
//!
//! What is *not* needed for light sleep, all measured: keeping the crystal
//! powered, moving `LP_FAST_CLK` to the RC oscillator, forcing the LP clock
//! gates open, opening the LP interrupt matrix's gate, keeping the PLLs
//! powered, holding the pads, leaving the CPU and functional clocks ungated,
//! and turning the minimum-sleep protection off. (Deep sleep needs the RC
//! oscillator on `LP_FAST_CLK`; see below.)
//!
//! Deep sleep ([`Pmu::deep_sleep`]) needs four further things, and the fourth is
//! the one that decides whether a sleep that powers a domain down ever completes:
//!
//! - **Every power domain comes out of reset held on.** All the
//!   `PMU_POWER_PD_*_CNTL` registers — the four HP domains, the LP
//!   peripherals and the DC-DC switch — reset with `FORCE_x_PU`,
//!   `FORCE_x_NO_RESET` and `FORCE_x_NO_ISO` set (they read `0x1c` on the
//!   board). Those overrides beat the state machine, so a sleep that asks for a
//!   domain to be powered down waits for a power-down that never happens.
//!   ESP-IDF clears the same bits once at boot in
//!   `pmu_power_domain_force_default()`; [`Pmu::init`] now does too.
//! - **The always-on domain needs a clock of its own.** `LP_FAST_CLK` comes out
//!   of reset on the crystal, and deep sleep powers the crystal down — so the
//!   PMU state machine, the `LP_DYN_SLOW_CLK` it times its state changes with,
//!   and the RTC watchdog all stop dead the moment the sleep starts.
//!   [`Pmu::deep_sleep`] moves the mux to the RC oscillator first, which
//!   `LP_SLEEP` keeps powered.
//! - **The domain has to be running from the board's converter before the state
//!   machine touches it.** ESP-IDF does that once per boot (`rtc_clk_init`'s
//!   "Switch to DCDC"): take the feedback divider out of the loop, raise
//!   `PMU_DCM_CTRL.ON_REQ` — a write trigger that reset leaves alone — settle,
//!   then put the divider back on the digital feedback path. [`Pmu::init`] runs
//!   the same sequence, and [`Pmu::deep_sleep`] hands the domain to the on-chip
//!   regulator before switching the converter off
//!   (`pmu_sleep_increase_ldo_volt` + `pmu_sleep_shutdown_dcdc`).
//! - **The state machine's own timing is a duration, not a cycle count.** See
//!   below; this is the one that made every sleep that powers a domain down
//!   latch half-way.
//!
//! ## The power-switch timing
//!
//! `PMU_POWER_WAIT_TIMER0/1`, `PMU_POWER_CK_WAIT_CNTL` and the analogue wait
//! fields of `PMU_SLP_WAKEUP_CNTL3/5/7` tell the state machine how long each
//! power switch, the regulators and the oscillators are given. They are
//! counters of the fast (or slow) low-power clock, so the values are only
//! meaningful together with the frequency those clocks run at: ESP-IDF stores
//! *microseconds* in its machine constants (`PMU_SLEEP_MC_DEFAULT`) and converts
//! them at sleep time (`pmu_sleep_param_config_default`). Written as raw cycle
//! counts from the reference manual, the power-up counter comes out more than ten
//! times too short — 32 instead of 437 on this board — and with that, **every**
//! sleep that powers a digital domain down latches in `HP_SWITCH`:
//! `PMU_MAIN_STATE.current_st = 2`, `target_st = 8`,
//! `PMU_ACTIVE_SWITCH_SLEEP_END_INT_RAW` never raised, and a wake source that
//! fires meanwhile is latched in `PMU_SLP_WAKEUP_STATUS0` and otherwise ignored.
//! The same fault hits light sleep with [`LightSleep::without_cnnt`]. With the
//! durations converted, both work: deep sleep cuts `PD_TOP`, `PD_CNNT`,
//! `PD_HP_MEM`, `PD_HP_CPU` and the LP peripheral domain and the RTC timer wakes
//! it (`wake cause = 0x2000`, reset cause `0x05`), and light sleep that switches
//! `PD_CNNT` off returns on every wake-up.
//!
//! Two things that look like misbehaviour but are not: a wake-up that lands
//! while the state machine is switching is only recorded, so a sleep that
//! requests an impossible transition still hangs (that is what the counters were
//! hiding); and the RTC watchdog, kept counting, is the only way out of a sleep
//! that never completes — which is why [`DeepSleep::keep_watchdog_running`]
//! exists and why the examples arm it.
//!
//! What was ruled out on the way, all by hardware runs: the converter
//! hand-shake done by hand or not at all, the CPU stall bit, `SLEEP_PRT_SEL`,
//! keeping the HP regulator powered through the sleep, letting the console drain
//! before the request, initialising no console at all, parking the second core,
//! holding the pads, and the state registers' values — the last three of which
//! match ESP-IDF's deep-sleep preset field for field.
//!
//! ## What the sleep turns off
//!
//! Deep sleep's supply settings follow ESP-IDF's preset: `LP_SLEEP` keeps no
//! gated oscillator at all — in that state the machine's `LP_DYN_FAST_CLK`
//! follows `LP_SLOW_CLK`, and the RTC timer and the watchdog count on the same
//! source, neither of which is behind these gates — `HP_SLEEP` keeps only the RC
//! oscillator (the driver points `LP_FAST_CLK` at it) and the LP PLL, and the
//! flash's own LDO channel (`SLP_MEM_DBIAS[3]`) goes away with the domain, so
//! the copy of the code the wake runs comes back from a freshly powered flash.
//! The one case that needs more is `LP_SLOW_CLK` on `XTAL32K`, which the driver
//! notices and keeps powered. Light sleep keeps the flash channel, because it
//! comes back in place.
//!
//! The external LDO channels follow the same rule: the one that feeds the
//! in-package PSRAM and the MPLL (`VO2`) keeps regulating through a sleep that
//! has taken down everything it supplies, so [`Pmu::deep_sleep`] switches it
//! off and [`Pmu::init`] switches it back on at the next boot — the channel's
//! voltage and owner survive in the always-on domain, so restoring the enable
//! bit restores the supply the memory was configured for.
//!
//! Two notes for anything that observes a sleep: the USB Serial/JTAG console
//! re-enumerates across one, so a host has to reopen the port, and its writes
//! are dropped while no host is attached, so a report printed straight after a
//! reset is lost unless the program waits or paces its writes first. LP SRAM, by
//! contrast, survives both the sleep and the reset that ends it, which is why
//! the `deep_sleep_lp` example keeps its record there.

use esp32p4_pac::{
    LP_AON_CLKRST, LP_TIMER, PMU, cache,
    lp_aon_clkrst::LpAonclkrstLpClkPoEn,
    lp_sys,
    lp_timer::{MainBuf0High, MainBuf0Low, Tar0High, Tar0Low, Tar1High, Tar1Low, Update},
    pmu,
};

use crate::clock::{ClockTree, Pll, RootSource, SocDividers};
use crate::gpio::InterruptType;
use crate::lp_gpio;
use crate::ramfunc;
use crate::regi2c;

/// Bits of `PMU_SLP_WAKEUP_CNTL2` / `PMU_SLP_WAKEUP_STATUS0` (TRM table 16.3-1).
///
/// One value plays both roles: what a caller arms before sleeping is the same
/// word the hardware reports after waking.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Wakeup(u32);

impl Wakeup {
    /// Nothing at all.
    pub const NONE: Self = Self(0);
    /// HP SDIO.
    pub const SDIO: Self = Self(1 << 0);
    /// The LP core poked `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP`.
    pub const LP_CORE_WAKEUP: Self = Self(1 << 1);
    /// The HP GPIO peripheral.
    ///
    /// Only usable while the HP system is merely clock-gated: TRM 10.4.6.1
    /// says the wake-up is *unavailable* once the HP system is powered down, so
    /// this bit cannot end a deep sleep however the pads are configured. The
    /// pad-based deep-sleep wake that works on this board is
    /// [`EXT_IO`](Self::EXT_IO) through [`Pmu::wakeup_pins`].
    pub const HP_GPIO: Self = Self(1 << 2);
    /// USB.
    pub const USB: Self = Self(1 << 3);
    /// HP UART 4, for light sleep only: the peripheral is in `PD_TOP`, which a
    /// deep sleep switches off. Arm the edge counter with
    /// [`Uart4::set_wakeup_edges`](crate::uart::Uart4::set_wakeup_edges).
    pub const HP_UART4: Self = Self(1 << 4);
    /// HP UART 3.
    pub const HP_UART3: Self = Self(1 << 5);
    /// HP UART 2.
    pub const HP_UART2: Self = Self(1 << 6);
    /// HP UART 1.
    pub const HP_UART1: Self = Self(1 << 7);
    /// HP UART 0.
    pub const HP_UART0: Self = Self(1 << 8);
    /// The LP GPIO peripheral: a pad edge or level, watched from the always-on
    /// domain.
    ///
    /// TRM chapter 11 ("LP GPIO 唤醒") is the one place that describes a pad
    /// waking a deep sleep: `LP_GPIO_PINn.WAKEUP_ENABLE` plus `INT_TYPE`. Arm it
    /// with [`Pmu::wakeup_lp_gpio`], which sets both — an enable without an
    /// `INT_TYPE` is a condition the hardware ignores.
    pub const LP_GPIO: Self = Self(1 << 9);
    /// LP UART.
    ///
    /// Only a bit definition: on this board the LP UART's edge counter never
    /// raised a wake request, with the threshold, the pad routing and a slow
    /// edge train all verified — see the roadmap's `pmu` notes. The sources that
    /// do work are [`EXT_IO`](Self::EXT_IO), [`LP_CORE_WAKEUP`](Self::LP_CORE_WAKEUP)
    /// and [`TIMER0`](Self::TIMER0).
    pub const LP_UART: Self = Self(1 << 10);
    /// The LP touch sensor.
    pub const TOUCH: Self = Self(1 << 11);
    /// The external wake-up inputs; see [`Pmu::wakeup_pins`].
    pub const EXT_IO: Self = Self(1 << 12);
    /// `RTC_TIMER` comparator 0; see [`Pmu::wakeup_timer`].
    pub const TIMER0: Self = Self(1 << 13);
    /// Brown-out detection.
    pub const BROWNOUT: Self = Self(1 << 14);
    /// The battery voltage dropped below its threshold.
    pub const VBAT_UNDERVOLTAGE: Self = Self(1 << 15);
    /// The LP core raised an exception.
    pub const LP_CORE_EXCEPTION: Self = Self(1 << 16);
    /// An ETM event; `PMU_TASK_SLEEP_REQ` is the opposite direction.
    pub const ETM: Self = Self(1 << 17);
    /// `RTC_TIMER` comparator 1.
    pub const TIMER1: Self = Self(1 << 18);
    /// LP I2S.
    pub const LP_I2S: Self = Self(1 << 19);
    /// The Ethernet MAC's pattern-match wake-up.
    pub const EMAC_PMT: Self = Self(1 << 20);
    /// The Ethernet MAC's low-power-idle signal.
    pub const EMAC_LPI: Self = Self(1 << 21);
    /// The other HP core woke this one up.
    pub const HP_CORE: Self = Self(1 << 22);

    /// An empty mask.
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// The raw bitmap, as the PMU expects it.
    #[inline]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether every source in `other` is set.
    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no source is set.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl core::ops::BitOr for Wakeup {
    type Output = Self;

    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl core::ops::BitOrAssign for Wakeup {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl core::fmt::Debug for Wakeup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Wakeup({:#010x})", self.0)
    }
}

/// Which supply feeds the powered HP domains in `HP_SLEEP`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum HpSupply {
    /// The board's DC-DC converter, through the PMU's feedback loop. This is
    /// what the reference manual recommends and what the Espressif boards use.
    #[default]
    Dcdc,
    /// The chip's own HP regulator. Pick this on a board with no DC-DC
    /// converter: with [`HpSupply::Dcdc`] the regulator is turned off during
    /// the sleep and the HP domain is fed from a pin nothing drives.
    Ldo,
}

/// How to enter light sleep.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LightSleep {
    /// What powers the HP domains while their clocks are stopped.
    pub supply: HpSupply,
    /// Turn the HP CNNT domain (USB and SDIO) off as well.
    ///
    /// Its registers and memory are lost, so nothing may touch USB or SDIO
    /// after the wake without initialising them again.
    pub power_down_cnnt: bool,
    /// Turn the top domain (the HP peripherals, the ROM and the L1 caches) off
    /// as well.
    ///
    /// The reference manual's `Light-sleep2`: everything in `PD_TOP` — the
    /// console, SPI, the UARTs, the cache controllers — comes back reset. Set it
    /// through [`LightSleep::without_top`], whose documentation says what is
    /// measured about it: the sleep does not come back yet.
    pub power_down_top: bool,
    /// Keep the main crystal running while the chip sleeps.
    ///
    /// The reference manual's light-sleep preset powers it down and runs the
    /// low-power domain from the RC oscillator; keeping it up costs power but
    /// removes the crystal's start-up time from the wake-up latency. The driver
    /// moves `LP_FAST_CLK` to the RC oscillator for the duration when the
    /// crystal is not kept.
    pub keep_xtal: bool,
    /// Pause the RTC watchdog while the chip sleeps.
    ///
    /// The default matches the reference manual's preset and what a working
    /// sleep wants: a watchdog that keeps counting while the CPU cannot feed it
    /// would reset the chip. Clearing it is the way to find out *why* a sleep
    /// never comes back — the watchdog then resets the chip instead of leaving
    /// it stopped.
    pub pause_watchdog: bool,
    /// Sources that are allowed to refuse the sleep request.
    ///
    /// A peripheral that is in the middle of something it cannot interrupt
    /// raises one of these, and the state machine abandons the switch instead of
    /// cutting its clock: the call then returns with an empty wake-up mask and
    /// [`Pmu::reject_cause`] naming the source. Empty by default, which means no
    /// request is ever refused.
    ///
    /// Only light sleep has it: the same request in deep sleep would leave the
    /// core parked with no way back, because the entry never returns.
    pub reject: Wakeup,
}

impl LightSleep {
    /// Keeps every power domain on and takes the HP domain from the DC-DC
    /// converter.
    #[inline]
    pub const fn new() -> Self {
        Self {
            supply: HpSupply::Dcdc,
            power_down_cnnt: false,
            power_down_top: false,
            keep_xtal: false,
            pause_watchdog: true,
            reject: Wakeup::empty(),
        }
    }

    /// Lets `sources` refuse the sleep request; see [`reject`](Self::reject).
    #[inline]
    pub const fn rejecting(mut self, sources: Wakeup) -> Self {
        self.reject = sources;
        self
    }

    /// Feeds the HP domain from the on-chip regulator instead.
    #[inline]
    pub const fn hp_ldo(mut self) -> Self {
        self.supply = HpSupply::Ldo;
        self
    }

    /// Turns the HP CNNT domain off for the duration of the sleep.
    #[inline]
    pub const fn without_cnnt(mut self) -> Self {
        self.power_down_cnnt = true;
        self
    }

    /// Turns the top peripheral domain off for the duration of the sleep.
    ///
    /// **This does not work on this die yet, and the sleep it produces never
    /// returns.** Measured (example `pd_top_sleep`): with `HP_SLEEP_PD_TOP_PD_EN`
    /// set, a 200 ms sleep ends in a reset whether the retention list carries the
    /// cache, the peripheral ranges or both. ESP-IDF's own support for the same
    /// mode on a rev3 die also powers the CPU down and comes back through the HP
    /// ROM with an MSPI repair kept in RTC memory; none of that machinery is here
    /// yet. See [`pau::retain_system`](crate::pau::retain_system) and the
    /// roadmap's `pmu` backlog.
    ///
    /// Leave the RTC watchdog counting
    /// ([`LightSleep::keep_watchdog_running`]) when trying it: the reset is what
    /// keeps the board usable.
    #[inline]
    pub const fn without_top(mut self) -> Self {
        self.power_down_top = true;
        self
    }

    /// Keeps the crystal running through the sleep.
    #[inline]
    pub const fn keep_xtal(mut self) -> Self {
        self.keep_xtal = true;
        self
    }

    /// Leaves the RTC watchdog counting while the chip sleeps, so a sleep that
    /// never wakes ends in a reset instead of a stopped chip.
    #[inline]
    pub const fn keep_watchdog_running(mut self) -> Self {
        self.pause_watchdog = false;
        self
    }
}

/// A set of power domains a deep sleep can leave powered.
///
/// Every domain the `HP_SLEEP` state machine can switch off has a bit here;
/// [`DeepSleep::keeping`] takes a set, and whatever is not in it goes down.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Keep(u32);

impl Keep {
    /// Nothing: every domain goes down.
    pub const NONE: Self = Self(0);
    /// `PD_TOP`: the top peripheral domain — USB Serial/JTAG, the UARTs, SPI,
    /// and the L1 caches.
    ///
    /// One of the bits that only shapes the `HP_SLEEP` leg of a deep sleep; see
    /// [`DeepSleep::keeping`].
    pub const PD_TOP: Self = Self(1 << 0);
    /// `PD_CNNT`: the connectivity domain (SDIO, GPSPI slave, ...).
    pub const PD_CNNT: Self = Self(1 << 1);
    /// `PD_HP_MEM`: the L2 memory.
    pub const PD_HP_MEM: Self = Self(1 << 2);
    /// `PD_HP_CPU`: the high-performance core itself.
    pub const PD_HP_CPU: Self = Self(1 << 3);
    /// The LP peripheral domain: LP CPU, LP UART, LP I2C, touch, LP ADC — and
    /// the RTC watchdog.
    ///
    /// The one bit that reaches the state a deep sleep ends in, so it is the one
    /// that changes what the sleep does.
    pub const LP_PERIPHERALS: Self = Self(1 << 4);
    /// Every HP domain, without the LP peripherals.
    pub const HP: Self = Self(0b0_1111);
    /// Every domain.
    pub const ALL: Self = Self(0b1_1111);

    /// The set with `other` added.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every domain in `other` is in this set.
    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether any domain in `other` is in this set.
    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// The raw bitmap.
    #[inline]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Builds a set from a bitmap, dropping bits that name no domain.
    #[inline]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits & Self::ALL.0)
    }
}

/// How to enter deep sleep.
///
/// Deep sleep cuts the HP domain: the CPU, its memories and every peripheral in
/// `PD_TOP`, `PD_CNNT` and the LP peripherals lose power. Only the always-on
/// domain — the PMU, the RTC timer, LP SRAM and the LP pads — stays up, which
/// is why the wake-up cause survives the reset the wake produces.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DeepSleep {
    /// The domains to leave powered; everything else is switched off.
    ///
    /// [`Keep::NONE`] cuts the lot, which is what a deep sleep normally means.
    pub keep: Keep,
    /// Leave the RTC watchdog counting through the sleep.
    ///
    /// Deep sleep is the one mode the core never comes back from, so the idea is
    /// that a sleep which never wakes ends in a reset instead of a stopped chip.
    /// It only helps if the watchdog is armed before the call (stage 0 =
    /// `RESET_SYSTEM` and the hold value scaled by
    /// `2^(1 + EFUSE_WDT_DELAY_SEL)`), this bit is set, **and** the LP
    /// peripheral domain is kept (see [`with_lp_peripherals`](Self::with_lp_peripherals)):
    /// the RTC watchdog lives in `PD_LP_PERI`, so a plain deep sleep takes it
    /// down with the domain. Measured both ways — with the domain kept it resets
    /// the chip in 1 s (`ResetReason::CoreRwdg`, ROM banner
    /// `HP_SYS_LP_WDT_RESET`), without it a 3 s sleep had to be ended by
    /// [`Pmu::wakeup_timer`]. `wdt_sleep` is the working recipe.
    pub keep_watchdog_running: bool,
}

impl DeepSleep {
    /// Powers down every domain deep sleep can power down.
    #[inline]
    pub const fn new() -> Self {
        Self {
            keep: Keep::NONE,
            keep_watchdog_running: false,
        }
    }

    /// Keeps the LP peripherals powered through the sleep.
    #[inline]
    pub const fn with_lp_peripherals(mut self) -> Self {
        self.keep = self.keep.union(Keep::LP_PERIPHERALS);
        self
    }

    /// Keeps exactly the domains in `keep` powered, and the rest off.
    ///
    /// The bits are independent, but they do not mean the same thing:
    ///
    /// - `LP_PERIPHERALS` reaches `LP_SLEEP_LP_DIG_POWER`, the state the sleep
    ///   ends in, so it keeps the LP peripherals (and the RTC watchdog inside
    ///   that domain) up for the whole sleep.
    /// - the HP bits reach `HP_SLEEP_DIG_POWER`, which describes the *transient*
    ///   `HP_SLEEP` state: a deep sleep's destination is `LP_SLEEP`, where the
    ///   HP domains are off. Measured (`keep_domains`, all five masks): neither a
    ///   marker in L2MEM nor an `MCPWM0` register survives, `Keep::ALL`
    ///   included, so the HP bits shape the switch rather than the sleep. Use a
    ///   light sleep ([`LightSleep`]) to keep HP state.
    #[inline]
    pub const fn keeping(mut self, keep: Keep) -> Self {
        self.keep = keep;
        self
    }

    /// Leaves the RTC watchdog counting through the sleep.
    #[inline]
    pub const fn keep_watchdog_running(mut self) -> Self {
        self.keep_watchdog_running = true;
        self
    }

    /// Sets every domain bit at once.
    ///
    /// [`Keep::ALL`] includes [`with_lp_peripherals`](Self::with_lp_peripherals),
    /// which is the part that has an effect on a deep sleep: the HP domains are
    /// off in `LP_SLEEP` whatever this says (see [`keeping`](Self::keeping)).
    /// Measured: with `Keep::ALL` the wake is still a full boot and the HP
    /// domains' contents are gone.
    #[inline]
    pub const fn keep_hp_domains(mut self) -> Self {
        self.keep = Keep::ALL;
        self
    }
}

/// The power management unit and the RTC timer it wakes up from.
pub struct Pmu<'d> {
    pmu: PMU,
    timer: LP_TIMER,
    clocks: &'d ClockTree,
    /// `LP_FAST_CLK` mux value to put back after a sleep that moved it.
    saved_fast: core::cell::Cell<u32>,
    /// `PMU_INT_RAW` as the last [`light_sleep`](Self::light_sleep) saw it.
    last_sleep_interrupt: core::cell::Cell<u32>,
}

impl<'d> Pmu<'d> {
    /// Takes the PMU and the `RTC_TIMER` block.
    ///
    /// The clock tree is part of the driver because a sleep moves it: the state
    /// machine switches the HP root clock to the crystal and turns the PLLs off,
    /// so the CPU has to be running from the crystal before the request goes
    /// out, exactly as ESP-IDF's `rtc_clk_cpu_freq_set_xtal_for_sleep` does.
    ///
    /// This also drops the power-domain force overrides the reset leaves set,
    /// which is the boot-time half of ESP-IDF's `pmu_init`: with them in place a
    /// sleep that powers a domain down cannot complete.
    pub fn init(pmu: PMU, timer: LP_TIMER, clocks: &'d ClockTree) -> Self {
        assert!(clocks.lp_slow_hz() > 0, "LP_SLOW_CLK must be running");

        // Release the power domains from the force states reset leaves them in.
        // Until this runs, no sleep that powers a domain down can complete.
        release_power_domains(&pmu);
        // A sleep that cut the PSRAM's channel left a marker behind; the memory
        // is unreachable until the channel is enabled again, and nothing may
        // touch it before that.
        restore_psram_supply(&pmu);
        // The domain has to be running from the external converter before the
        // state machine is asked to switch it, or the switch never completes.
        switch_to_dcdc(&pmu);
        // The rest of ESP-IDF's `pmu_init`: analogue settings the v3 dies need
        // and the reset values do not provide.
        apply_analog_defaults();

        // The RTC timer and the LP pads sit behind the LP bus clock, which
        // nothing switches on for them.
        let aon = &unsafe { &*LP_AON_CLKRST::PTR }.lp_aonclkrst_lp_clk_po_en;
        aon.modify_bits(|v| {
            v | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_LP_BUS_OEN
                | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_AON_SLOW_OEN
                | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_AON_FAST_OEN
                | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_SLOW_OEN
                | LpAonclkrstLpClkPoEn::LP_AONCLKRST_CLK_FAST_OEN
        });

        timer
            .date
            .modify_bits(|v| v | esp32p4_pac::lp_timer::Date::CLK_EN);

        // The state machine applies the `HP_ACTIVE` configuration again when it
        // comes back, so that configuration has to describe the state the chip
        // runs in: root clock enabled, every functional clock on, the PLLs
        // powered, nothing stalled. Its reset value does not — `ICG_SYS_CLOCK_EN`
        // and `XPD_PLL` both come up 0 — and the bootloader is not guaranteed to
        // have written it, so a wake would return to a state with no clock.
        let block = &pmu;
        block.hp_active_dig_power.write_bits(0);
        block.hp_active_icg_hp_func.write_bits(u32::MAX);
        block.hp_active_icg_hp_apb.write_bits(u32::MAX);
        block.hp_active_hp_sys_cntl.write_bits(0);
        block.hp_active_hp_ck_power.write_bits(
            pmu::HpActiveHpCkPower::HP_ACTIVE_XPD_PLL_MASK
                | pmu::HpActiveHpCkPower::HP_ACTIVE_XPD_PLL_I2C_MASK,
        );
        block
            .hp_active_sysclk
            .write_bits(pmu::HpActiveSysclk::HP_ACTIVE_ICG_SYS_CLOCK_EN);
        block
            .hp_active_xtal
            .write_bits(pmu::HpActiveXtal::HP_ACTIVE_XPD_XTAL);
        // The analog operating point belongs to that state too: its reset value
        // has the bias generator off and puts the DC-DC feedback path in LDO
        // mode, so a wake would return to a different supply than the one the
        // core was running from.
        block.hp_active_bias.modify_bits(|v| {
            (v & !(pmu::HpActiveBias::HP_ACTIVE_DCM_MODE_MASK
                | pmu::HpActiveBias::HP_ACTIVE_XPD_BIAS))
                | (1 << pmu::HpActiveBias::HP_ACTIVE_DCM_MODE_OFFSET)
                | pmu::HpActiveBias::HP_ACTIVE_XPD_BIAS
        });

        Self {
            pmu,
            timer,
            clocks,
            saved_fast: core::cell::Cell::new(0),
            last_sleep_interrupt: core::cell::Cell::new(0),
        }
    }

    /// Obtains a handle without ownership checks.
    ///
    /// # Safety
    ///
    /// [`init`](Self::init) must have run, and no other handle may be used at the
    /// same time.
    #[inline]
    pub unsafe fn steal(clocks: &'d ClockTree) -> crate::Steal<Self> {
        crate::Steal(Self {
            pmu: unsafe { PMU::steal() },
            timer: unsafe { LP_TIMER::steal() },
            clocks,
            saved_fast: core::cell::Cell::new(0),
            last_sleep_interrupt: core::cell::Cell::new(0),
        })
    }

    /// The underlying PMU register block.
    #[inline]
    pub fn regs(&self) -> &pmu::RegisterBlock {
        &self.pmu
    }

    /// `LP_SLOW_CLK` in Hz, as the sleep state machine's waits are converted.
    ///
    /// This is the configured frequency. Durations given to
    /// [`wakeup_timer`](Self::wakeup_timer) are converted with
    /// [`timer_hz`](Self::timer_hz) instead, which is the measured one once the
    /// clocks have been calibrated.
    #[inline]
    pub fn slow_hz(&self) -> u32 {
        self.clocks.lp_slow_hz()
    }

    /// The frequency the RTC timer really counts at.
    ///
    /// Equal to [`slow_hz`](Self::slow_hz) until
    /// [`ClockTree::calibrate_lp_slow`](crate::clock::ClockTree::calibrate_lp_slow)
    /// has measured the oscillator against the crystal. Watchdog timeouts and
    /// anything else expressed in timer ticks belong on this one.
    #[inline]
    pub fn timer_hz(&self) -> u32 {
        self.clocks.lp_slow_timer_hz()
    }

    /// The `RTC_TIMER` count.
    ///
    /// `BUF0` is a snapshot that only moves on the `UPDATE` command, so every
    /// read latches it first.
    pub fn timer_ticks(&self) -> u64 {
        self.timer.update.write_bits(Update::MAIN_TIMER_UPDATE);
        for _ in 0..8 {
            core::hint::spin_loop();
        }
        let low = self.timer.main_buf0_low.read_bits() & MainBuf0Low::MAIN_TIMER_BUF0_LOW_MASK;
        let high = self.timer.main_buf0_high.read_bits() & MainBuf0High::MAIN_TIMER_BUF0_HIGH_MASK;
        (u64::from(high) << 32) | u64::from(low)
    }

    /// Arms [`Wakeup::TIMER0`] `micros` microseconds from now.
    ///
    /// Nothing else has to be enabled: the PMU watches comparator 0 directly,
    /// so the timer's own interrupt stays off.
    pub fn wakeup_timer(&self, micros: u64) {
        let ticks = micros.saturating_mul(u64::from(self.timer_hz())) / 1_000_000;
        self.wakeup_timer_ticks(ticks);
    }

    /// Arms [`Wakeup::TIMER1`] `micros` microseconds from now.
    ///
    /// The second comparator is what makes a sleep with two deadlines possible:
    /// a first event that samples something and goes back to sleep, and a later
    /// one that ends the sleep, or a deadline that a wake-up source can cancel.
    pub fn wakeup_timer1(&self, micros: u64) {
        let ticks = micros.saturating_mul(u64::from(self.timer_hz())) / 1_000_000;
        self.wakeup_timer1_ticks(ticks);
    }

    /// Arms [`Wakeup::TIMER1`] `ticks` `LP_SLOW_CLK` cycles from now.
    pub fn wakeup_timer1_ticks(&self, ticks: u64) {
        let target = self.timer_ticks().wrapping_add(ticks);
        let timer = &self.timer;
        timer
            .tar1_high
            .modify_bits(|v| v & !Tar1High::MAIN_TIMER_TAR_EN1);
        timer
            .tar1_low
            .write_bits(target as u32 & Tar1Low::MAIN_TIMER_TAR_LOW1_MASK);
        timer
            .tar1_high
            .write_bits((target >> 32) as u32 & Tar1High::MAIN_TIMER_TAR_HIGH1_MASK);
        timer.update.write_bits(Update::MAIN_TIMER_UPDATE);
        timer
            .tar1_high
            .modify_bits(|v| v | Tar1High::MAIN_TIMER_TAR_EN1);
        timer.int_clr.write_bits(u32::MAX);
    }

    /// Disarms comparator 1.
    pub fn cancel_timer1(&self) {
        self.timer
            .tar1_high
            .modify_bits(|v| v & !Tar1High::MAIN_TIMER_TAR_EN1);
        self.timer.int_clr.write_bits(u32::MAX);
    }

    /// Arms [`Wakeup::TIMER0`] `ticks` `LP_SLOW_CLK` cycles from now.
    pub fn wakeup_timer_ticks(&self, ticks: u64) {
        let target = self.timer_ticks().wrapping_add(ticks);
        let timer = &self.timer;
        // Disarm first: writing the low word of a live comparator can make it
        // match a target it never had.
        timer
            .tar0_high
            .modify_bits(|v| v & !Tar0High::MAIN_TIMER_TAR_EN0);
        timer
            .tar0_low
            .write_bits(target as u32 & Tar0Low::MAIN_TIMER_TAR_LOW0_MASK);
        timer
            .tar0_high
            .write_bits((target >> 32) as u32 & Tar0High::MAIN_TIMER_TAR_HIGH0_MASK);
        timer.update.write_bits(Update::MAIN_TIMER_UPDATE);
        timer
            .tar0_high
            .modify_bits(|v| v | Tar0High::MAIN_TIMER_TAR_EN0);
        // Comparator 0 latches its flag when it matches; a stale one would be
        // read as a wake-up that never happened.
        timer.int_clr.write_bits(u32::MAX);
    }

    /// Whether comparator 0 has matched since the last [`wakeup_timer`](Self::wakeup_timer).
    ///
    /// Diagnostic only: the PMU watches the comparator itself, so a sleep does
    /// not need this flag.
    #[inline]
    pub fn timer_fired(&self) -> bool {
        self.timer.int_raw.read_bits() & esp32p4_pac::lp_timer::IntRaw::SOC_WAKEUP_INT_RAW != 0
    }

    /// Disarms [`Wakeup::TIMER0`].
    pub fn cancel_timer(&self) {
        self.timer
            .tar0_high
            .modify_bits(|v| v & !Tar0High::MAIN_TIMER_TAR_EN0);
        self.timer.int_clr.write_bits(u32::MAX);
    }

    /// Arms [`Wakeup::EXT_IO`] for the LP pins in `pins`.
    ///
    /// `pins` is the bitmap of pins that may wake the chip and `high` is the
    /// bitmap of those that wake on a high level; a pin in `pins` but not in
    /// `high` wakes on a low level. A zero `pins` disables the source. There are
    /// 16 LP pads, so the bitmap is a `u16`; the register has room for 32 but
    /// only these 16 bits are wired up.
    ///
    /// The pads have to be inputs already: `esp32p4-lp`'s `LpPin` puts them into
    /// that state and enables the input path. A pin driven by the LP GPIO
    /// matrix keeps its level, which is what makes it a wake-up source at all.
    pub fn wakeup_pins(&self, pins: u16, high: u16) {
        let pmu = &self.pmu;
        pmu.ext_wakeup_sel.write_bits(u32::from(pins));
        pmu.ext_wakeup_lv.write_bits(u32::from(pins & high));
        // A record left by an earlier wake would read as if a pin of this one
        // had fired.
        pmu.ext_wakeup_cntl
            .modify_bits(|v| v | pmu::ExtWakeupCntl::EXT_WAKEUP_STATUS_CLR);
        pmu.ext_wakeup_cntl
            .modify_bits(|v| v & !pmu::ExtWakeupCntl::EXT_WAKEUP_STATUS_CLR);
    }

    /// The LP pins that woke the chip, as a bitmap. Only meaningful when
    /// [`Wakeup::EXT_IO`] is among the causes.
    #[inline]
    pub fn pins_woken(&self) -> u16 {
        self.pmu.ext_wakeup_st.read_bits() as u16
    }

    /// Arms [`Wakeup::LP_GPIO`]: the LP GPIO block's own detector on a pad.
    ///
    /// This is the pad wake the reference manual gives for a **deep** sleep
    /// (chapter 11, "LP GPIO 唤醒"): each pad has a `WAKEUP_ENABLE` and an
    /// `INT_TYPE` in the LP GPIO block, it accepts edges as well as levels, and
    /// the manual makes it conditional on the LP peripheral domain being
    /// powered — so [`DeepSleep::with_lp_peripherals`] is the safe pairing.
    /// Measured on this board (`lp_gpio_wake`): the detector also fires from a
    /// plain deep sleep, with `LP_SLEEP_LP_DIG_POWER` reading back
    /// `0x80000000`, which the manual does not explain; the driver takes the
    /// documented route rather than rely on it.
    ///
    /// An `INT_TYPE` of zero means "no condition", so a pad armed through
    /// [`lp_gpio::arm_wakeup_output`] — which only sets the enable bit for the
    /// `EXT_IO` comparator — does *not* wake anything until this call gives it
    /// one. That, not the domain, is what the earlier attempts at this source
    /// were missing.
    ///
    /// [`Wakeup::HP_GPIO`] is the other way round: it needs the HP domain alive
    /// and only works from a light sleep.
    ///
    /// The pad's electrical side is the caller's: it has to be an input
    /// (`lp_gpio::arm_wakeup_output` leaves a driven output that also works,
    /// because the detector reads the pad's level, not its direction).
    ///
    /// # Panics
    ///
    /// Panics when `pins` names a pad above 15.
    pub fn wakeup_lp_gpio(&self, pins: u16, trigger: InterruptType) {
        lp_gpio::enable_wakeup_sampling();
        for pin in 0..lp_gpio::COUNT {
            if pins & (1 << pin) != 0 {
                lp_gpio::configure_wakeup(pin, trigger);
            }
        }
        // A latch another session left behind reads as if this sleep had fired.
        lp_gpio::clear_wakeup_status();
    }

    /// Arms [`Wakeup::HP_GPIO`]: the HP GPIO block's per-pad level detector.
    ///
    /// `pins` is the bitmap of pads that may wake the chip and `high` the bitmap
    /// of those that wake on a high level; a pad in `pins` but not in `high`
    /// wakes on a low level. A zero `pins` disables the source.
    ///
    /// TRM chapter 11 is explicit that this one only reaches a light sleep:
    /// while the HP system is merely clock-gated the detector compares the pad
    /// against `GPIO_PINn.INT_TYPE`, and with the HP domain powered down there is
    /// nothing left to compare. A deep sleep needs [`wakeup_lp_gpio`] or
    /// [`wakeup_pins`].
    ///
    /// The pad still has to be an HP GPIO input: the detector samples what the
    /// GPIO peripheral sees, so a pad the LP matrix owns does not reach it.
    ///
    /// Afterwards, `GPIO_STATUS`/`GPIO_STATUS1` say which pads met the
    /// condition — [`Pin::interrupt_status`](crate::gpio::Pin::interrupt_status)
    /// reads one — and this call clears those bits before arming. The LP GPIO
    /// block's own status ([`lp_gpio::wakeup_status`]) is a different register
    /// and stays clear on this path.
    ///
    /// # Panics
    ///
    /// Panics when `pins` names a pad above 54.
    pub fn wakeup_gpio(&self, pins: u64, high: u64) {
        assert!(pins >> 55 == 0, "the HP GPIO block only has pads 0..=54");
        // The detector counts on the LP IO clock even for the HP pads' path,
        // and it is off by default (`rtc_io_ll.h`: "LP_IO Wake-up function does
        // not depend on LP_IO Matrix, but uses its clock to sample").
        lp_gpio::enable_wakeup_sampling();
        for pin in 0..55u32 {
            if pins & (1 << pin) == 0 {
                continue;
            }
            let level = if high & (1 << pin) != 0 {
                InterruptType::HighLevel
            } else {
                InterruptType::LowLevel
            };
            // SAFETY: `GPIO_PINn` is `PIN0` plus 4 * n, and the block has a
            // register for every pad up to 54.
            let pin_reg = unsafe {
                let base = esp32p4_pac::GPIO::PTR as *mut u8;
                &mut *(base.add(GPIO_PIN_BASE + 4 * pin as usize) as *mut u32)
            };
            let type_bits = (level as u32) << esp32p4_pac::gpio::Pin0::INT_TYPE_OFFSET;
            let value = *pin_reg;
            *pin_reg = (value
                & !(esp32p4_pac::gpio::Pin0::INT_TYPE_MASK
                    | esp32p4_pac::gpio::Pin0::WAKEUP_ENABLE_MASK))
                | type_bits
                | esp32p4_pac::gpio::Pin0::WAKEUP_ENABLE;
        }
        // The pads' own status latch is what reports this wake afterwards, so a
        // bit another session left behind would read as if this sleep had fired.
        let gpio = unsafe { &*esp32p4_pac::GPIO::PTR };
        gpio.status_w1tc.write_bits(pins as u32);
        gpio.status1_w1tc.write_bits((pins >> 32) as u32);
    }

    /// Moves the HP domain onto the chip's own regulator and stops the board's
    /// converter.
    ///
    /// A board with a converter is supplied by it from [`Pmu::init`] on: the
    /// chip only closes a feedback loop around it. This undoes that — the
    /// internal HP regulator takes the load at a raised bias, the converter is
    /// switched off, and the bias comes back down to the active value.
    ///
    /// The regulator is the part [`Pvt::enable_auto_dbias`](crate::pvt::Pvt::enable_auto_dbias)
    /// steers, so the loop refuses to run while the converter carries the
    /// domain: it would have nothing to regulate. This is how to give it
    /// something. Boards without a converter are in this state already.
    ///
    /// **Lower the clock first.** The regulator is the one the chip uses for
    /// power-up and for sleep, not one that is specified to feed the core at
    /// full speed; ESP-IDF never runs from it above the crystal's 40 MHz.
    ///
    /// [`switch_to_dcdc`](Pmu::switch_to_dcdc) hands the domain back.
    pub fn run_from_internal_regulator(&self) {
        self.switch_to_hp_ldo();
        self.shutdown_dcdc();
    }

    /// Hands the HP domain back to the board's converter.
    ///
    /// The inverse of [`run_from_internal_regulator`](Pmu::run_from_internal_regulator):
    /// the converter is started and its own target set to at least the bias the
    /// regulator was trimmed to, so the hand-over cannot sag. The regulator is
    /// left on, below the converter's output, carrying no current.
    pub fn switch_to_dcdc(&self) {
        switch_to_dcdc(&self.pmu);
    }

    /// The sources that woke the chip.
    ///
    /// Also meaningful after a deep-sleep wake: the PMU lives in the always-on
    /// domain, so its status survives the reset.
    #[inline]
    pub fn wake_cause(&self) -> Wakeup {
        Wakeup(self.pmu.slp_wakeup_status0.read_bits() & pmu::SlpWakeupStatus0::WAKEUP_CAUSE_MASK)
    }

    /// `PMU_INT_RAW` as the last [`light_sleep`](Self::light_sleep) left its
    /// wait loop.
    ///
    /// Bit 31 is "a wake-up source fired" and bit 30 is "a source refused the
    /// request", the two ways that loop ends. Read it when
    /// [`reject_cause`](Self::reject_cause) is empty but the sleep was over
    /// before it started: a request the hardware ends in microseconds is one
    /// whose wake conditions were already true, and the cause register then
    /// holds whatever the previous session left there.
    #[inline]
    pub fn last_sleep_interrupt(&self) -> u32 {
        self.last_sleep_interrupt.get()
    }

    /// The sources that refused a sleep request, if any did.
    #[inline]
    pub fn reject_cause(&self) -> Wakeup {
        Wakeup(self.pmu.slp_wakeup_status1.read_bits() & pmu::SlpWakeupStatus1::REJECT_CAUSE_MASK)
    }

    /// The PMU's own state machine word, for diagnostics.
    #[inline]
    pub fn main_state(&self) -> u32 {
        self.pmu.main_state.read_bits()
    }

    /// Enters light sleep with `sources` armed and returns why it woke.
    ///
    /// `sources` is what may wake the chip, but the sources themselves are
    /// armed by their own calls — [`wakeup_timer`](Self::wakeup_timer) and
    /// [`wakeup_pins`](Self::wakeup_pins) — so a caller that enables
    /// [`Wakeup::TIMER0`] without arming the comparator sleeps until something
    /// else happens.
    ///
    /// A request that a source refuses — [`LightSleep::rejecting`] — returns an
    /// empty mask and leaves the source in [`reject_cause`](Self::reject_cause):
    /// the chip never slept, so there is no wake-up to report. The status
    /// register still holds what the last real wake left in it, which is why the
    /// refusal is read from the interrupt that ended the wait instead.
    ///
    /// Interrupts are disabled for the duration: an enabled interrupt would be
    /// taken the moment the core starts again, before the pad sleep select is
    /// back to "active".
    pub fn light_sleep(&self, sources: Wakeup, config: LightSleep) -> Wakeup {
        self.light_sleep_inner(sources, config, None)
    }

    /// A light sleep that saves and restores registers.
    ///
    /// `retention` is run by the hardware: the state machine copies the blocks
    /// it names to memory as it enters the sleep and back as it leaves, so a
    /// wake brings the peripherals back configured without the CPU doing
    /// anything. Measured on the board: the backup buffer holds the registers'
    /// values after the wake, and a sleep of 200 ms returns on its timer with
    /// `wake cause 0x2000`.
    ///
    /// **This is the mechanism, not the power saving.** Powering `PD_TOP` down
    /// is what the list is *for*, and it needs more than this driver has today:
    /// the state machine brings that domain back reset, so the list has to carry
    /// everything the core needs to keep running — the cache configuration and
    /// its invalidate sequence, the flash controller's timing, the HP system and
    /// interrupt-matrix registers, the pads — before the first instruction after
    /// the wake can even be fetched. ESP-IDF builds that set in
    /// `system_periph_retention.c`; the description format and the state-machine
    /// hand-over here are what it needs to be ported onto.
    ///
    /// The list lives in HP RAM and has to stay there: the block reads it with
    /// the CPU stopped, so the buffers are written back through the cache before
    /// the sleep and invalidated after it.
    pub fn light_sleep_retaining(
        &self,
        sources: Wakeup,
        config: LightSleep,
        retention: &mut crate::pau::Retention<'_>,
    ) -> Wakeup {
        self.light_sleep_inner(sources, config, Some(retention))
    }

    fn light_sleep_inner(
        &self,
        sources: Wakeup,
        config: LightSleep,
        mut retention: Option<&mut crate::pau::Retention<'_>>,
    ) -> Wakeup {
        let root = self.clocks.root_source();
        let dividers = self.clocks.dividers();
        self.setup_retention(retention.as_deref_mut());
        self.setup_sleep(sources, config);
        self.cpu_to_xtal();
        let (cause, interrupt) = crate::interrupt::free(|_| enter_sleep(&self.pmu));
        self.last_sleep_interrupt.set(interrupt);
        self.cpu_restore(root, dividers);
        self.teardown_sleep(config);
        self.teardown_retention(retention);
        if interrupt & pmu::IntRaw::SOC_SLEEP_REJECT_INT_RAW != 0 {
            Wakeup::NONE
        } else {
            cause
        }
    }

    /// Runs the CPU from the crystal at 40 MHz, which is the only clock the
    /// state machine can gate and restore on its own.
    fn cpu_to_xtal(&self) {
        // SAFETY: the caller is about to stop the CPU, and this is the sequence
        // ESP-IDF uses (`rtc_clk_cpu_freq_to_xtal`): the source first, because
        // the update bit does not cover the CPU mux, then the divider chain.
        unsafe {
            self.clocks.set_root_source(RootSource::Xtal);
            self.clocks.set_dividers(SocDividers {
                cpu: 1,
                mem: 1,
                sys: 1,
                apb: 1,
            });
        }
    }

    /// Puts the root clock and the dividers back the way they were.
    ///
    /// A sleep that did not keep the PLLs leaves them powered down with their
    /// analog dividers gone. The CPU's own PLL comes back first, because
    /// switching `ROOT_CLK` onto a powered-down one is what stops the CPU for
    /// good; the system PLL follows, since everything that takes a 48 MHz clock
    /// from it — the USB PHY and this console among them — is dead without it.
    /// The memory and audio PLLs are the caller's: they have no single owner to
    /// restore.
    fn cpu_restore(&self, root: RootSource, dividers: SocDividers) {
        // The HP domain takes the analog bus master with it, and every analog
        // register write goes through it. Bring it back before touching a PLL.
        crate::regi2c::init();
        let sources = self.clocks.sources();
        // SAFETY: `ROOT_CLK` runs from the crystal here, so nothing uses either
        // PLL while it is being reprogrammed.
        unsafe {
            self.clocks
                .set_pll_frequency(Pll::Spll, sources.spll_hz / 1_000_000);
            if root == RootSource::Cpll {
                self.clocks
                    .set_pll_frequency(Pll::Cpll, sources.cpll_hz / 1_000_000);
            }
        }
        // SAFETY: the dividers are raised before the faster source is selected,
        // which is the order `set_dividers` itself uses.
        unsafe {
            self.clocks.set_dividers(dividers);
            self.clocks.set_root_source(root);
        }
    }

    fn setup_sleep(&self, sources: Wakeup, config: LightSleep) {
        if !config.keep_xtal {
            self.saved_fast.set(self.lp_fast_select());
            self.set_lp_fast_select(LP_FAST_RC_FAST);
        }
        self.prepare_light_sleep(config);
        self.arm(sources, config.reject);
    }

    /// Wires the list to the state machine, which runs it in both directions.
    ///
    /// The backup happens on the way into the sleep and the restore on the way
    /// out, both without the CPU: `HP_SLEEP_BACKUP` says "copy to memory as you
    /// go", `HP_ACTIVE_BACKUP` says "copy back as you come back", and the mode
    /// fields pick the transfer direction and the entry the address lives in.
    /// `backup_clk` is the functional-clock gate the block uses while it walks
    /// the list, and both states need it open.
    fn setup_retention(&self, retention: Option<&mut crate::pau::Retention<'_>>) {
        let Some(retention) = retention else {
            // A later plain sleep must not try to run a list that is no longer
            // there.
            self.clear_retention_bits();
            return;
        };
        let pmu = &self.pmu;
        crate::pau::configure_for_sleep(retention.head());
        retention.writeback();

        let backup_to_memory = 1 << REGDMA_BACKUP_TO_MEMORY;
        pmu.hp_sleep_backup.modify_bits(|v| {
            (v & !(pmu::HpSleepBackup::HP_ACTIVE2SLEEP_BACKUP_MODE_MASK
                | pmu::HpSleepBackup::HP_ACTIVE2SLEEP_BACKUP_EN))
                | (backup_to_memory
                    << pmu::HpSleepBackup::HP_ACTIVE2SLEEP_BACKUP_MODE_OFFSET)
                | pmu::HpSleepBackup::HP_ACTIVE2SLEEP_BACKUP_EN
        });
        // Restore: the entry the always-on copy names, in the other direction.
        pmu.hp_active_backup.modify_bits(|v| {
            (v & !(pmu::HpActiveBackup::HP_SLEEP2ACTIVE_BACKUP_MODE_MASK
                | pmu::HpActiveBackup::HP_SLEEP2ACTIVE_BACKUP_EN))
                | pmu::HpActiveBackup::HP_SLEEP2ACTIVE_BACKUP_EN
        });
        pmu.hp_sleep_backup_clk.write_bits(u32::MAX);
        pmu.hp_active_backup_clk.write_bits(u32::MAX);
    }

    /// Lets go of the list once the wake is done.
    fn teardown_retention(&self, retention: Option<&mut crate::pau::Retention<'_>>) {
        self.clear_retention_bits();
        if let Some(retention) = retention {
            // The block wrote the buffers while the cache was off; whatever the
            // CPU still has cached from before is stale.
            retention.invalidate();
        }
    }

    fn clear_retention_bits(&self) {
        self.pmu.hp_sleep_backup.modify_bits(|v| {
            v & !(pmu::HpSleepBackup::HP_ACTIVE2SLEEP_BACKUP_MODE_MASK
                | pmu::HpSleepBackup::HP_ACTIVE2SLEEP_BACKUP_EN)
        });
        self.pmu.hp_active_backup.modify_bits(|v| {
            v & !(pmu::HpActiveBackup::HP_SLEEP2ACTIVE_BACKUP_MODE_MASK
                | pmu::HpActiveBackup::HP_SLEEP2ACTIVE_BACKUP_EN)
        });
    }

    fn teardown_sleep(&self, config: LightSleep) {
        if !config.keep_xtal {
            self.set_lp_fast_select(self.saved_fast.get());
        }
        self.finish();
    }

    /// Enters deep sleep; the chip restarts when a wake-up source fires.
    ///
    /// Never returns. The wake-up cause is still readable afterwards with
    /// [`wake_cause`](Self::wake_cause): the PMU lives in the always-on domain,
    /// so neither the reset nor the power cut clears it.
    ///
    /// `sources` selects what may wake the chip; the sources themselves are
    /// armed by [`wakeup_timer`](Self::wakeup_timer) and
    /// [`wakeup_pins`](Self::wakeup_pins) before the call.
    ///
    /// The HP domain goes away, and with it the flash cache, so the entry runs
    /// from RAM and never touches flash again. The flash's own LDO channel
    /// (`VO1`) goes with the domain (`SLP_MEM_DBIAS[3]`), and the channel that
    /// feeds the in-package PSRAM and the MPLL is switched off explicitly, so a
    /// sleep draws the always-on domain and nothing else.
    pub fn deep_sleep(&self, sources: Wakeup, config: DeepSleep) -> ! {
        self.switch_to_hp_ldo();
        self.prepare_deep_sleep(config);
        // The crystal goes away with the HP domain, and `LP_FAST_CLK` is what
        // the always-on domain runs from once the sleep starts: the PMU state
        // machine itself, the `LP_DYN_SLOW_CLK` that times its state changes,
        // and the RTC watchdog that counts on the same clock. With the mux left
        // on `XTAL_CLK` the whole low-power domain stops dead the moment the
        // crystal is powered down — the sleep never ends and no watchdog can
        // end it either. Move the mux to the RC oscillator first, which the
        // `LP_SLEEP` state keeps powered, exactly as the light-sleep path does
        // before it stops the crystal.
        self.set_lp_fast_select(LP_FAST_RC_FAST);
        // The converter is only cut when the domains it feeds are going away;
        // with them kept powered it has to stay in the loop.
        if !config.keep.intersects(Keep::HP) {
            self.shutdown_dcdc();
        }
        // Deep sleep has no reject mask: a refused request would leave the core
        // parked in `enter_deep_sleep` with nothing to return to.
        self.arm(sources, Wakeup::empty());
        // The L1 cache loses power with the domain it lives in, so its dirty
        // lines have to reach the memory first. ESP-IDF does the same writeback
        // through the cache's sync engine right before it raises the request
        // (`pmu_sleep_cache_sync_items`).
        // The cache and the PSRAM controller live in `PD_TOP`: with that domain
        // kept, neither the writeback nor the supply cut applies.
        if !config.keep.contains(Keep::PD_TOP) {
            self.writeback_l1_dcache();
            self.cut_psram_supply();
        }
        self.cpu_to_xtal();
        // Interrupts go off and the request goes out from RAM: from that store
        // until the domain is gone the core must not fetch a single instruction
        // from flash, so nothing between them may return through a frame that
        // lives there.
        crate::rt::interrupt::disable();
        enter_deep_sleep(&self.pmu)
    }

    /// Sends every dirty L1 data-cache line to memory through the cache's sync
    /// engine, the way ESP-IDF does before a sleep that powers the domain down.
    fn writeback_l1_dcache(&self) {
        let cache = unsafe { &*esp32p4_pac::CACHE::PTR };
        cache.sync_addr.write_bits(0);
        cache.sync_size.write_bits(0);
        cache.sync_map.write_bits(CACHE_MAP_L1_DCACHE);
        cache.sync_ctrl.modify_bits(|v| {
            (v & !cache::SyncCtrl::SYNC_RGID_MASK) | (0 << cache::SyncCtrl::SYNC_RGID_OFFSET)
        });
        cache
            .sync_ctrl
            .modify_bits(|v| v | cache::SyncCtrl::WRITEBACK_ENA);
        while cache.sync_ctrl.read_bits() & cache::SyncCtrl::SYNC_DONE == 0 {
            core::hint::spin_loop();
        }
    }

    /// Cuts the supply of the in-package PSRAM.
    ///
    /// The memory hangs off the chip's own `VO2` channel
    /// (`PMU_EXT_LDO_P1_0P1A`, LDO channel 2), which also feeds the MPLL. The
    /// channel keeps regulating through a sleep that has taken every domain
    /// down, so the memory sits there drawing its standby current for nothing.
    /// ESP-IDF disables it right before it raises the request
    /// (`ldo_ll_enable(LDO_ID2UNIT(CONFIG_ESP_LDO_CHAN_PSRAM_DOMAIN), false)`)
    /// and lets the next boot's PSRAM bring-up enable it again.
    ///
    /// The rest of the channel's configuration lives in the always-on domain and
    /// survives the sleep, so the boot that follows only has to set `XPD` back —
    /// which [`init`](Self::init) does when it finds the marker left here. Call
    /// it before the request goes out and after the cache has been written back:
    /// from here on nothing may touch the memory.
    fn cut_psram_supply(&self) {
        lp_store8().modify_bits(|v| v | PSRAM_RAIL_CUT);
        self.pmu.ext_ldo_p10p1a.clr_0p1a_xpd_1();
    }

    /// Moves the HP domain onto the chip's own regulator.
    ///
    /// The board's DC-DC converter is what feeds the domain; the chip only
    /// closes a feedback loop around it. That loop regulates the very domain
    /// the sleep is about to switch off, so it has to be let go of first. The
    /// internal HP regulator takes the load at a raised bias, and the
    /// converter's own target is lowered so that the two do not overshoot each
    /// other during the hand-over. ESP-IDF's `pmu_sleep_increase_ldo_volt` does
    /// the same, and then waits 185 µs before cutting the converter.
    fn switch_to_hp_ldo(&self) {
        let pmu = &self.pmu;
        pmu.hp_active_hp_regulator0.modify_bits(|v| {
            (v & !pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_MASK)
                | (HP_LDO_TAKEOVER_DBIAS
                    << pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_OFFSET)
                | pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_XPD
        });
        pmu.hp_active_bias.modify_bits(|v| {
            (v & !pmu::HpActiveBias::HP_ACTIVE_DCM_VSET_MASK)
                | (DCDC_TAKEOVER_VSET << pmu::HpActiveBias::HP_ACTIVE_DCM_VSET_OFFSET)
        });
        crate::delay::delay_us(LDO_TAKEOVER_US);
    }

    /// Disables the DC-DC converter, which is safe once the HP regulator
    /// carries the domain.
    ///
    /// With the converter still enabled and the domain it regulates switched
    /// off, its feedback loop is open: the output is no longer regulated, and
    /// the core has been seen to stop dead the moment the converter is cut
    /// without the regulator in place. The bias then comes back down to the
    /// active value, which the wake reads again from `HP_ACTIVE`.
    fn shutdown_dcdc(&self) {
        let pmu = &self.pmu;
        // `PMU_DCM_CTRL` is the converter's hand-shake register. The reference
        // manual's register chapter does not cover it and the PAC has no field
        // for it; the offset and the bits come from the vendor header
        // (`pmu_reg.h`): `PMU_DCM_CTRL_REG` at `0x204`, `PMU_DCDC_OFF_REQ` at
        // bit 1, `PMU_DCDC_DONE_FORCE` at bit 7.
        unsafe {
            let dcm_ctrl = (pmu as *const _ as *mut u8).add(PMU_DCM_CTRL_OFFSET) as *mut u32;
            dcm_ctrl.write_volatile(DCDC_OFF_REQ | DCDC_DONE_FORCE);
        }
        pmu.hp_active_hp_regulator0.modify_bits(|v| {
            (v & !pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_MASK)
                | (HP_ACTIVE_DBIAS
                    << pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_OFFSET)
        });
    }

    /// Programs the `HP_SLEEP` and `LP_SLEEP` states for a sleep that cuts the
    /// HP domain.
    fn prepare_deep_sleep(&self, config: DeepSleep) {
        let pmu = &self.pmu;

        // A deep sleep hands the domain to the on-chip regulator and takes the
        // converter out of the loop, so the state the machine comes back to must
        // not put the converter back into feedback mode by itself: the next boot
        // enables it deliberately (`rtc_clk_init`), and a converter switching
        // into a loop whose domain was just powered up glitches the rail. Same
        // as ESP-IDF's `pmu_ll_hp_set_dcm_mode(HP_ACTIVE, 0)` for deep sleep.
        pmu.hp_active_bias
            .modify_bits(|v| v & !pmu::HpActiveBias::HP_ACTIVE_DCM_MODE_MASK);

        // Everything in the HP domain goes, unless the caller asked to keep it:
        // the CPU, the peripherals, the USB/SDIO domain and the memories. The
        // DC-DC switch follows the domains, since with them gone there is
        // nothing left for the converter to regulate.
        //
        // `PD_HP_CPU` is bit 29 of the register; the register table in the PAC
        // predates the CPU power domain that the v3 dies have, so it is spelled
        // out here rather than taken from the field constants.
        //
        // With `keep_hp_domains` the same state machine is asked only to gate
        // clocks and stall the core, which is the `HP_SLEEP` preset.
        {
            let keep = config.keep;
            let mut bits = 0;
            if !keep.contains(Keep::PD_TOP) {
                bits |= pmu::HpSleepDigPower::HP_SLEEP_PD_TOP_PD_EN;
            }
            if !keep.contains(Keep::PD_CNNT) {
                bits |= pmu::HpSleepDigPower::HP_SLEEP_PD_CNNT_PD_EN;
            }
            if !keep.contains(Keep::PD_HP_MEM) {
                bits |= pmu::HpSleepDigPower::HP_SLEEP_PD_HP_MEM_PD_EN;
            }
            if !keep.contains(Keep::PD_HP_CPU) {
                bits |= HP_SLEEP_PD_CPU_PD_EN;
            }
            // The converter is switched off only when nothing it feeds stays
            // up: `..._PD_EN` means "power it down", so a kept domain must
            // leave this bit clear.
            if !keep.intersects(Keep::HP) {
                bits |= pmu::HpSleepDigPower::HP_SLEEP_DCDC_SWITCH_PD_EN;
            }
            pmu.hp_sleep_dig_power.write_bits(bits);
        }
        pmu.hp_sleep_icg_hp_func.write_bits(0);
        pmu.hp_sleep_icg_hp_apb.write_bits(0);
        pmu.hp_sleep_hp_ck_power.write_bits(
            pmu::HpSleepHpCkPower::HP_SLEEP_I2C_ISO_EN
                | pmu::HpSleepHpCkPower::HP_SLEEP_I2C_RETENTION,
        );
        // ESP-IDF's `PMU_HP_SLEEP_DIGITAL_CONFIG_DEFAULT`: the wake-up on a
        // UART byte is enabled and the core is stalled as the state machine
        // takes the domain down. The pads are not held — on the v3 dies holding
        // the LP pads leaks through the JTAG pins that live on them — and the
        // RTC watchdog is left counting, which is meant to be the last resort for
        // a sleep that never wakes (see `keep_watchdog_running`: on this board it
        // has not been observed to fire yet).
        pmu.hp_sleep_hp_sys_cntl.write_bits(
            pmu::HpSleepHpSysCntl::HP_SLEEP_UART_WAKEUP_EN
                | pmu::HpSleepHpSysCntl::HP_SLEEP_DIG_CPU_STALL
                | if config.keep_watchdog_running {
                    0
                } else {
                    pmu::HpSleepHpSysCntl::HP_SLEEP_DIG_PAUSE_WDT
                },
        );
        pmu.hp_sleep_sysclk.write_bits(
            pmu::HpSleepSysclk::HP_SLEEP_SYS_CLK_SLP_SEL | pmu::HpSleepSysclk::HP_SLEEP_ICG_SLP_SEL,
        );
        pmu.hp_sleep_xtal.write_bits(0);
        // `SLP_MEM_DBIAS[3]` is the flash's own LDO channel. ESP-IDF's
        // deep-sleep preset leaves it off (`xpd_0p1a` is only set for a wake-up
        // that keeps the domain), so the flash loses power here and the ROM
        // brings it back on the wake; the light-sleep path keeps it on, because
        // that one comes back in place.
        pmu.hp_sleep_hp_regulator0.write_bits(
            DEEP_SLEEP_DBIAS << pmu::HpSleepHpRegulator0::HP_SLEEP_HP_REGULATOR_DBIAS_OFFSET,
        );
        pmu.hp_sleep_hp_regulator1.write_bits(0);
        pmu.hp_sleep_bias
            .write_bits(pmu::HpSleepBias::SLEEP | pmu::HpSleepBias::HP_SLEEP_PD_CUR);

        // The LP peripheral domain stays powered in `HP_SLEEP` whatever the
        // caller wants: the reference manual only lets it change state on the
        // `HP_SLEEP → LP_SLEEP` switch, and ESP-IDF's preset leaves it on here
        // too (`PMU_SLEEP_POWER_CONFIG_DEFAULT` sets `peri_pd_en` only for the
        // `LP_SLEEP` state).
        pmu.hp_sleep_lp_dig_power.write_bits(0);
        // The RC oscillator and the LP PLL, plus whatever `LP_SLOW_CLK` is
        // running from: the state machine walks out of the sleep on that clock,
        // and the RTC timer and the watchdog count on it. With the slow RC
        // oscillator — the reset choice and the only one without a power gate —
        // nothing else is needed, which is what ESP-IDF's deep-sleep preset
        // describes for its default configuration.
        let slow_clock = match self.clocks.lp_slow_source() {
            Some(crate::clock::LpSlowSource::Xtal32k) => {
                pmu::HpSleepLpCkPower::HP_SLEEP_XPD_XTAL32K
            }
            // `OscSlow` is fed from outside the chip; `RcSlow` has no gate.
            _ => 0,
        };
        pmu.hp_sleep_lp_ck_power.write_bits(
            pmu::HpSleepLpCkPower::HP_SLEEP_XPD_LPPLL
                | pmu::HpSleepLpCkPower::HP_SLEEP_XPD_FOSC_CLK
                | slow_clock,
        );
        // The LP regulator has to stay on: it feeds the PMU itself.
        pmu.hp_sleep_lp_regulator0.write_bits(
            pmu::HpSleepLpRegulator0::HP_SLEEP_LP_REGULATOR_XPD
                | (DEEP_SLEEP_LP_ACTIVE_DBIAS
                    << pmu::HpSleepLpRegulator0::HP_SLEEP_LP_REGULATOR_DBIAS_OFFSET),
        );
        pmu.hp_sleep_lp_regulator1.write_bits(
            DEEP_SLEEP_LP_DRV_B << pmu::HpSleepLpRegulator1::HP_SLEEP_LP_REGULATOR_DRV_B_OFFSET,
        );

        pmu.lp_sleep_lp_dig_power
            .write_bits(if config.keep.contains(Keep::LP_PERIPHERALS) {
                0
            } else {
                pmu::LpSleepLpDigPower::LP_SLEEP_PD_LP_PERI_PD_EN
            });
        // Nothing in `LP_SLEEP` needs a gated oscillator: the state machine's
        // `LP_DYN_FAST_CLK` follows `LP_SLOW_CLK` there (TRM "low-power
        // clocks"), and the RTC timer and the watchdog count on
        // `LP_DYN_SLOW_CLK`, from the same source. Neither the RC slow
        // oscillator nor an externally supplied one has a gate, so this is
        // safe for every choice of source.
        pmu.lp_sleep_lp_ck_power.write_bits(0);
        pmu.lp_sleep_xtal.write_bits(0);
        pmu.lp_sleep_lp_regulator0.write_bits(
            pmu::LpSleepLpRegulator0::LP_SLEEP_LP_REGULATOR_XPD
                | (DEEP_SLEEP_LP_DBIAS
                    << pmu::LpSleepLpRegulator0::LP_SLEEP_LP_REGULATOR_DBIAS_OFFSET),
        );
        pmu.lp_sleep_lp_regulator1.write_bits(0);
        pmu.lp_sleep_bias.write_bits(
            pmu::LpSleepBias::SLEEP
                | pmu::LpSleepBias::LP_SLEEP_PD_CUR
                | (DEEP_SLEEP_ATTEN << pmu::LpSleepBias::LP_SLEEP_DBG_ATTEN_OFFSET),
        );

        // The analogue block needs longer to settle when everything comes back
        // from a cold start.
        pmu.slp_wakeup_cntl3.modify_bits(|v| {
            (v & !pmu::SlpWakeupCntl3::SLEEP_PRT_SEL_MASK)
                | (SLEEP_PROTECT_BOTH << pmu::SlpWakeupCntl3::SLEEP_PRT_SEL_OFFSET)
        });
        self.program_wait_cycles();
    }

    /// The `LP_FAST_CLK` source, as the mux holds it.
    fn lp_fast_select(&self) -> u32 {
        unsafe { &*LP_AON_CLKRST::PTR }
            .lp_aonclkrst_lp_clk_conf
            .lp_aonclkrst_fast_clk_sel()
    }

    /// Points `LP_FAST_CLK` at a source.
    fn set_lp_fast_select(&self, select: u32) {
        unsafe { &*LP_AON_CLKRST::PTR }
            .lp_aonclkrst_lp_clk_conf
            .write_lp_aonclkrst_fast_clk_sel(select);
    }

    /// Programs the `HP_SLEEP` state and the LP system's own state for it.
    ///
    /// The values follow the reference manual's light-sleep presets with every
    /// power domain kept on: the system clock is gated, the CPU is stalled, the
    /// watchdogs are paused, and the crystal follows [`LightSleep::keep_xtal`].
    fn prepare_light_sleep(&self, config: LightSleep) {
        let pmu = &self.pmu;

        // HP power: nothing is switched off unless asked, and the DC-DC switch
        // stays closed.
        pmu.hp_sleep_dig_power
            .write_bits(
                if config.power_down_cnnt {
                    pmu::HpSleepDigPower::HP_SLEEP_PD_CNNT_PD_EN
                } else {
                    0
                } | if config.power_down_top {
                    pmu::HpSleepDigPower::HP_SLEEP_PD_TOP_PD_EN
                } else {
                    0
                },
            );
        // Every functional clock stops; the root clock is gated through
        // `sysclk` below. The diagnostic mode keeps all of them instead.
        pmu.hp_sleep_icg_hp_func.write_bits(0);
        pmu.hp_sleep_icg_hp_apb.write_bits(0);
        // The analogue I2C master keeps its state so a peripheral that needs it
        // after the wake does not have to be told again.
        pmu.hp_sleep_hp_ck_power.write_bits(
            pmu::HpSleepHpCkPower::HP_SLEEP_I2C_ISO_EN
                | pmu::HpSleepHpCkPower::HP_SLEEP_I2C_RETENTION,
        );
        let pause_wdt = if config.pause_watchdog {
            pmu::HpSleepHpSysCntl::HP_SLEEP_DIG_PAUSE_WDT
        } else {
            0
        };
        pmu.hp_sleep_hp_sys_cntl.write_bits(
            pmu::HpSleepHpSysCntl::HP_SLEEP_DIG_CPU_STALL
                | pause_wdt
                | pmu::HpSleepHpSysCntl::HP_SLEEP_UART_WAKEUP_EN,
        );
        // The core clock goes away and comes back from the XTAL, which is
        // already running.
        pmu.hp_sleep_sysclk.write_bits(
            pmu::HpSleepSysclk::HP_SLEEP_SYS_CLK_SLP_SEL | pmu::HpSleepSysclk::HP_SLEEP_ICG_SLP_SEL,
        );
        pmu.hp_sleep_xtal.write_bits(if config.keep_xtal {
            pmu::HpSleepXtal::HP_SLEEP_XPD_XTAL
        } else {
            0
        });

        // The HP regulator: either the DC-DC feedback loop or the on-chip
        // regulator, with the bias current of the active state either way.
        let (xpd, dcm_mode, dcm_vset) = match config.supply {
            HpSupply::Dcdc => (0, 1, DCDC_SLEEP_VSET),
            HpSupply::Ldo => (1, 0, 0),
        };
        // With the crystal gone the HP regulator runs at the minimum bias the
        // reference manual allows for the sleep; with it up, the active bias.
        let (dbias, pd_cur, bias_sleep): (u32, u32, u32) = if config.keep_xtal {
            (HP_ACTIVE_DBIAS, 0, 0)
        } else {
            (HP_SLEEP_DBIAS, 1, 1)
        };
        pmu.hp_sleep_hp_regulator0.write_bits(
            (dbias << pmu::HpSleepHpRegulator0::HP_SLEEP_HP_REGULATOR_DBIAS_OFFSET)
                | (FLASH_LDO_ON
                    << pmu::HpSleepHpRegulator0::HP_SLEEP_HP_REGULATOR_SLP_MEM_DBIAS_OFFSET)
                | (xpd << pmu::HpSleepHpRegulator0::HP_SLEEP_HP_REGULATOR_XPD_OFFSET),
        );
        pmu.hp_sleep_hp_regulator1.write_bits(0);
        // The bias generator has to stay on: `pd_cur` and `bias_sleep` are what
        // the deep-sleep preset uses to shut it down, and with it go the XTAL
        // and every analogue block the wake-up path needs.
        pmu.hp_sleep_bias.write_bits(
            (dcm_mode << pmu::HpSleepBias::HP_SLEEP_DCM_MODE_OFFSET)
                | (dcm_vset << pmu::HpSleepBias::HP_SLEEP_DCM_VSET_OFFSET)
                | (pd_cur << pmu::HpSleepBias::HP_SLEEP_PD_CUR_OFFSET)
                | (bias_sleep << pmu::HpSleepBias::SLEEP_OFFSET),
        );

        // The LP system keeps running: its regulator and its RC oscillators
        // stay up, only the LP PLL goes away.
        pmu.hp_sleep_lp_dig_power.write_bits(0);
        pmu.hp_sleep_lp_ck_power.write_bits(
            pmu::HpSleepLpCkPower::HP_SLEEP_XPD_FOSC_CLK
                | pmu::HpSleepLpCkPower::HP_SLEEP_XPD_XTAL32K
                | pmu::HpSleepLpCkPower::HP_SLEEP_XPD_RC32K,
        );
        pmu.hp_sleep_lp_regulator0.write_bits(
            pmu::HpSleepLpRegulator0::HP_SLEEP_LP_REGULATOR_XPD
                | (LP_ACTIVE_DBIAS << pmu::HpSleepLpRegulator0::HP_SLEEP_LP_REGULATOR_DBIAS_OFFSET),
        );
        pmu.hp_sleep_lp_regulator1.write_bits(0);

        // `LP_SLEEP` is not entered by this call; the registers are left in the
        // same "everything on" shape an earlier sleep may have put them in.
        pmu.lp_sleep_lp_dig_power.write_bits(0);
        pmu.lp_sleep_lp_ck_power.write_bits(
            pmu::LpSleepLpCkPower::LP_SLEEP_XPD_FOSC_CLK
                | pmu::LpSleepLpCkPower::LP_SLEEP_XPD_XTAL32K
                | pmu::LpSleepLpCkPower::LP_SLEEP_XPD_RC32K,
        );
        pmu.lp_sleep_xtal
            .write_bits(pmu::LpSleepXtal::LP_SLEEP_XPD_XTAL);
        pmu.lp_sleep_lp_regulator0.write_bits(
            pmu::LpSleepLpRegulator0::LP_SLEEP_LP_REGULATOR_XPD
                | (LP_SLEEP_DBIAS << pmu::LpSleepLpRegulator0::LP_SLEEP_LP_REGULATOR_DBIAS_OFFSET),
        );
        pmu.lp_sleep_lp_regulator1.write_bits(0);
        // `bias_sleep` has to be set with `pd_cur`; the field is spelled
        // `SLEEP` in the register table.
        pmu.lp_sleep_bias
            .write_bits(pmu::LpSleepBias::SLEEP | pmu::LpSleepBias::LP_SLEEP_PD_CUR);

        // Timing: the minimum sleep length, the settling windows and the digital
        // power-switch counters, all derived from their durations.
        pmu.slp_wakeup_cntl3.modify_bits(|v| {
            (v & !pmu::SlpWakeupCntl3::SLEEP_PRT_SEL_MASK)
                | (SLEEP_PROTECT_BOTH << pmu::SlpWakeupCntl3::SLEEP_PRT_SEL_OFFSET)
        });
        self.program_wait_cycles();
    }

    /// Programs the state machine's own timing: how long a sleep has to last to
    /// count, how long the analogue blocks and the oscillators are given to
    /// settle, and how long each digital power switch is given to complete.
    ///
    /// These are durations, not constants: ESP-IDF converts its machine constants
    /// — microseconds — with the low-power clocks' periods at sleep time
    /// (`pmu_sleep_param_config_default`). Written as the reference manual's raw
    /// cycle counts, the power-up counter comes out more than ten times too short
    /// (32 instead of 437 with a 17.5 MHz fast clock), the state machine gives the
    /// domain no time to come back, and the sleep that powers anything down
    /// latches in the switching state.
    ///
    /// The rates are the tree's nominal ones, not a measurement of the RC
    /// oscillators. These waits are minimum times, and `RC_SLOW` really runs
    /// some 16 % below its nameplate on this board, so the programmed counts
    /// come out about 20 % longer than the microseconds above ask for — margin
    /// against the oscillators drifting with temperature. Feeding the measured
    /// rate in instead works (every wait was bisected in on its own, in pairs
    /// and all together) but leaves almost no margin and buys nothing.
    fn program_wait_cycles(&self) {
        let pmu = &self.pmu;
        let slow = |us: u32| us_to_cycles(us, self.clocks.lp_slow_hz());
        let fast = |us: u32| us_to_cycles(us, self.clocks.lp_fast_hz());

        let min_slp = slow(MIN_SLEEP_TIME_US);
        pmu.slp_wakeup_cntl3.modify_bits(|v| {
            (v & !(pmu::SlpWakeupCntl3::LP_MIN_SLP_VAL_MASK
                | pmu::SlpWakeupCntl3::HP_MIN_SLP_VAL_MASK))
                | (min_slp << pmu::SlpWakeupCntl3::HP_MIN_SLP_VAL_OFFSET)
                | (min_slp << pmu::SlpWakeupCntl3::LP_MIN_SLP_VAL_OFFSET)
        });

        // The LP settling window is an 8-bit target with a 2-bit shift on top.
        let (target, expand) = encode_analog_wait(slow(LP_ANALOG_WAIT_US));
        pmu.slp_wakeup_cntl5.modify_bits(|v| {
            (v & !(pmu::SlpWakeupCntl5::LP_ANA_WAIT_TARGET_MASK | LP_ANA_WAIT_EXPAND_MASK))
                | (target << pmu::SlpWakeupCntl5::LP_ANA_WAIT_TARGET_OFFSET)
                | (expand << LP_ANA_WAIT_EXPAND_SHIFT)
        });
        pmu.slp_wakeup_cntl7.modify_bits(|v| {
            (v & !pmu::SlpWakeupCntl7::ANA_WAIT_TARGET_MASK)
                | (slow(HP_ANALOG_WAIT_US) << pmu::SlpWakeupCntl7::ANA_WAIT_TARGET_OFFSET)
        });

        pmu.power_wait_timer0.write_bits(
            (POWERDOWN_WAIT_CYCLES << pmu::PowerWaitTimer0::DG_HP_POWERDOWN_TIMER_OFFSET)
                | (fast(HP_POWER_UP_WAIT_US) << pmu::PowerWaitTimer0::DG_HP_POWERUP_TIMER_OFFSET)
                | (fast(POWER_SUPPLY_WAIT_US) << pmu::PowerWaitTimer0::DG_HP_WAIT_TIMER_OFFSET),
        );
        pmu.power_wait_timer1.write_bits(
            (POWERDOWN_WAIT_CYCLES << pmu::PowerWaitTimer1::DG_LP_POWERDOWN_TIMER_OFFSET)
                | (fast(LP_POWER_UP_WAIT_US) << pmu::PowerWaitTimer1::DG_LP_POWERUP_TIMER_OFFSET)
                | (fast(POWER_SUPPLY_WAIT_US) << pmu::PowerWaitTimer1::DG_LP_WAIT_TIMER_OFFSET),
        );
        pmu.power_ck_wait_cntl.write_bits(
            (fast(PLL_STABLE_WAIT_US) << pmu::PowerCkWaitCntl::PMU_WAIT_PLL_STABLE_OFFSET)
                | (fast(XTAL_STABLE_WAIT_US) << pmu::PowerCkWaitCntl::PMU_WAIT_XTL_STABLE_OFFSET),
        );
    }

    /// Programs the wake-up and reject masks and clears what an earlier sleep
    /// left behind.
    fn arm(&self, sources: Wakeup, reject: Wakeup) {
        let pmu = &self.pmu;
        // `PMU_SLP_REJECT_EN` is set even when nothing may refuse the sleep.
        // ESP-IDF's `pmu_ll_hp_set_reject_enable` does the same unconditionally,
        // and it is not optional: with this bit clear the state machine still
        // enters `HP_SLEEP` but no wake-up source is ever sampled, so the core
        // never comes back. The mask next to it is what a peripheral raises to
        // refuse the request.
        pmu.slp_wakeup_cntl1.write_bits(
            pmu::SlpWakeupCntl1::SLP_REJECT_EN
                | (reject.bits() & pmu::SlpWakeupCntl1::SLEEP_REJECT_ENA_MASK),
        );
        pmu.slp_wakeup_cntl2
            .write_bits(sources.bits() & pmu::SlpWakeupCntl2::WAKEUP_ENA_MASK);
        pmu.hp_int_clr.write_bits(u32::MAX);
        pmu.slp_wakeup_cntl4
            .modify_bits(|v| v | pmu::SlpWakeupCntl4::SLP_REJECT_CAUSE_CLR);
    }

    /// Wakes the LP core that is sleeping on its own request.
    ///
    /// The companion of `esp32p4_lp::lp::pmu::sleep_lp`: that writes
    /// `LP_CPU_PWR1.SLEEP_REQ`, this writes `HP_LP_CPU_COMM.HP_TRIGGER_LP`. The
    /// core's wake-up enable has to include the HP-trigger bit, which
    /// `LpCore::start` sets, so a core started through the driver accepts this
    /// out of the box.
    pub fn trigger_lp_core(&self) {
        self.pmu.hp_lp_cpu_comm.trigger_hp_trigger_lp();
    }

    /// Lets the LP core be woken by the same sources the HP core sleeps on.
    ///
    /// The LP core is the one part of the chip that keeps running while the HP
    /// domain is off, which is what makes it useful as a co-processor or a
    /// watcher for the sleep itself. `sources` uses the same bitmap as the
    /// sleep's wake-up mask; [`Wakeup::LP_CORE_EXCEPTION`] is the LP core's way
    /// of waking the HP side in turn.
    ///
    /// The LP core's own entry point, its idle behaviour and its shared memory
    /// are `esp32p4-lp`'s; this only wires the wake-up matrix.
    pub fn wakeup_lp_core(&self, sources: Wakeup) {
        self.pmu
            .lp_cpu_pwr2
            .write_lp_cpu_wakeup_en(sources.bits() & pmu::SlpWakeupCntl2::WAKEUP_ENA_MASK);
    }

    /// Undoes what the sleep entry changed.
    fn finish(&self) {
        let pmu = &self.pmu;
        pmu.slp_wakeup_cntl2.write_bits(0);
        pmu.hp_int_clr.write_bits(u32::MAX);
        pmu.slp_wakeup_cntl4
            .modify_bits(|v| v & !pmu::SlpWakeupCntl4::SLP_REJECT_CAUSE_CLR);
    }
}

// Values from the reference manual's light-sleep preset (TRM chapter 16) and
// the vendor HAL's defaults for the same state.
/// Durations the state machine is timed with, from ESP-IDF's machine constants
/// for this chip (`PMU_SLEEP_MC_DEFAULT`). They are converted to cycle counts
/// with the oscillators that run at the time; see
/// [`Pmu::program_wait_cycles`].
const MIN_SLEEP_TIME_US: u32 = 450;
const HP_ANALOG_WAIT_US: u32 = 260;
const LP_ANALOG_WAIT_US: u32 = 154;
const POWER_SUPPLY_WAIT_US: u32 = 2;
const HP_POWER_UP_WAIT_US: u32 = 26;
const LP_POWER_UP_WAIT_US: u32 = 2;
const XTAL_STABLE_WAIT_US: u32 = 250;
const PLL_STABLE_WAIT_US: u32 = 50;
/// The LP analogue wait counter's shift sits right below the target, and the
/// PAC's register map does not carry it.
const LP_ANA_WAIT_EXPAND_SHIFT: u32 = 22;
const LP_ANA_WAIT_EXPAND_MASK: u32 = 0x3 << LP_ANA_WAIT_EXPAND_SHIFT;

/// The power-down counter is not something the sleep has to wait out; ESP-IDF
/// leaves it at its reset value.
const POWERDOWN_WAIT_CYCLES: u32 = 255;

/// `us` worth of cycles of a clock running at `hz`.
fn us_to_cycles(us: u32, hz: u32) -> u32 {
    ((us as u64 * hz as u64) / 1_000_000) as u32
}

/// Splits a cycle count into the 8-bit target and 2-bit shift the LP analogue
/// wait counter takes, as ESP-IDF's `pmu_ll_lp_set_analog_wait_target_cycle`
/// does for the v3 dies.
fn encode_analog_wait(cycles: u32) -> (u32, u32) {
    match cycles {
        0..=255 => (cycles, 0),
        256..=510 => (cycles.div_ceil(2), 1),
        _ => (cycles.div_ceil(4), 2),
    }
}

const SLEEP_PROTECT_BOTH: u32 = 2;
/// `LP_FAST_CLK` mux value for `RC_FAST_CLK`.
const LP_FAST_RC_FAST: u32 = 0;
pub(crate) const HP_ACTIVE_DBIAS: u32 = 24;
/// Bias with the crystal off, from the reference manual's preset.
const HP_SLEEP_DBIAS: u32 = 1;
/// DC-DC output voltage code during sleep, for the converter the reference
/// design uses (a TLV62569).
const DCDC_SLEEP_VSET: u32 = 14;
/// `SLP_MEM_DBIAS[3]` is the flash's own LDO channel (`VO1`). Light sleep keeps
/// it on, because it comes back in place and runs from flash; deep sleep leaves
/// it off and lets the ROM power the flash again on the wake.
const FLASH_LDO_ON: u32 = 1 << 3;
/// `LP_SYS.LP_STORE8[1]`: the sleep before this boot cut the PSRAM's supply, so
/// the channel has to be enabled again before anything reaches the memory.
const PSRAM_RAIL_CUT: u32 = 1 << 1;
/// `HP_SLEEP_PD_CPU_PD_EN`: the CPU's own power domain, which the v3 dies have.
const HP_SLEEP_PD_CPU_PD_EN: u32 = 1 << 29;
const LP_ACTIVE_DBIAS: u32 = 29;
const LP_SLEEP_DBIAS: u32 = 12;
/// Bias, attenuation and settling values the reference manual gives for deep
/// sleep, from its preset and the vendor HAL's defaults for the same state.
const DEEP_SLEEP_DBIAS: u32 = 0;
const DEEP_SLEEP_LP_ACTIVE_DBIAS: u32 = 26;
const DEEP_SLEEP_LP_DRV_B: u32 = 0x7;
const DEEP_SLEEP_LP_DBIAS: u32 = 23;
const DEEP_SLEEP_ATTEN: u32 = 12;
/// Bias the HP regulator runs at while it takes the domain over from the
/// converter, and the converter code it is handed over from.
pub(crate) const HP_LDO_TAKEOVER_DBIAS: u32 = 30;
pub(crate) const DCDC_TAKEOVER_VSET: u32 = 24;
/// How long the regulator is given to settle before the converter is cut, from
/// ESP-IDF (`LDO_POWER_TAKEOVER_PREPARATION_TIME_US`).
const LDO_TAKEOVER_US: u32 = 185;
/// `PMU_DCM_CTRL` sits at `0x204` in the PMU's register block. The reference
/// manual's register chapter does not cover it, so the PAC has no field for it.
const PMU_DCM_CTRL_OFFSET: usize = 0x204;
/// `PMU_DCDC_OFF_REQ` and `PMU_DCDC_DONE_FORCE`, from the vendor header.
pub(crate) const DCDC_OFF_REQ: u32 = 1 << 1;
pub(crate) const DCDC_DONE_FORCE: u32 = 1 << 7;
/// The converter's write triggers share the register's low nibble.
const DCDC_REQ_MASK: u32 = 0xf;
const DCDC_ON_REQ: u32 = 1 << 0;
/// Takes the converter's feedback divider out of the loop.
const DCDC_FB_RES_FORCE_PD: u32 = 1 << 11;
/// `PMU_HP_ACTIVE_HP_REGULATOR0` and the read-only code of the bias the
/// regulator was trimmed to, which the converter has to match.
const PMU_HP_ACTIVE_HP_REGULATOR0_OFFSET: usize = 0x28;
const HP_DBIAS_VOL_SHIFT: u32 = 9;
const HP_DBIAS_VOL_MASK: u32 = 0x1f << HP_DBIAS_VOL_SHIFT;
/// `HP_CALI_ACTIVE_DCM_VSET_DEFAULT` from ESP-IDF: about 1.25 V out of the
/// converter the reference design uses.
const DCDC_ACTIVE_VSET: u32 = 27;
const DCDC_SETTLE_US: u32 = 1_000;
/// `CACHE_MAP_L1_DCACHE`, from the ROM's `cache.h`: the map bit the cache's sync
/// engine takes for the L1 data cache.
const CACHE_MAP_L1_DCACHE: u32 = 1 << 4;
/// `LP_SYS.SYS_CTRL`, whose `LP_FIB_SEL` has to leave its reset value for the
/// converter's feedback to reach the die.
const LP_FIB_SEL_SWITCH: u32 = 0xef;
/// `PMU_POWER_PD_HP_CPU_CNTL` sits at `0x218`. It is the CPU power domain that
/// the v3 dies added, and the PAC's register map predates it, so it is reached
/// by offset like `PMU_DCM_CTRL` above.
const PMU_POWER_PD_HP_CPU_CNTL_OFFSET: usize = 0x218;
/// Bit 2 of the state machine's backup-mode fields: the transfer direction.
/// The low two bits pick which `PAU_LINK_ADDR_n` the address comes from.
const REGDMA_BACKUP_TO_MEMORY: u32 = 2;
/// `GPIO_PIN0` is at `0x74` in the HP GPIO block, one word per pad.
const GPIO_PIN_BASE: usize = 0x74;
/// `LP_SYS.HP_MEM_AUX_CTRL`/`LP_MEM_AUX_CTRL` bits `[2:0]`: the mode the memory
/// macros run in (`MEM_AUX_*` in ESP-IDF's `lp_sys_ll.h`).
const MEM_AUX_MODE_MASK: u32 = 0b111;
/// The mode ESP-IDF selects on a v3 die, and the one the registers come out of
/// reset without.
const MEM_AUX_DEEPSLEEP: u32 = 0b100;

/// The analogue settings ESP-IDF's `pmu_init` leaves behind on a v3 die.
///
/// None of them is a sleep feature as such, which is why they are easy to miss:
/// one is the operating mode of the memory macros, the others trim the bias
/// reference the regulators, the converters and the PVT comparison all share.
fn apply_analog_defaults() {
    if crate::efuse::chip_version().major() < 3 {
        // Earlier dies have neither the modes nor the trims; ESP-IDF gates the
        // same three writes on the same condition.
        return;
    }

    // The memory macros' low-power mode. It reads 0 out of reset on this board
    // (`0x2070`), and ESP-IDF sets it to `MEM_AUX_DEEPSLEEP` for both the HP
    // and the LP memories once at boot and never touches it again — the mode is
    // what the macros use while their domain is powered down in a sleep.
    let lp_sys = unsafe { &*esp32p4_pac::LP_SYS::PTR };
    lp_sys
        .hp_mem_aux_ctrl
        .modify_bits(|v| (v & !MEM_AUX_MODE_MASK) | MEM_AUX_DEEPSLEEP);
    lp_sys
        .lp_mem_aux_ctrl
        .modify_bits(|v| (v & !MEM_AUX_MODE_MASK) | MEM_AUX_DEEPSLEEP);

    // The 1.1 V bias reference the regulators, the PVT comparison and the
    // converters are all measured against (`I2C_BIAS_DREG_1P1` and
    // `..._PVT`). ESP-IDF writes the die's trimmed value right after
    // `pmu_init`; leaving it at whatever the bootloader left makes the PVT loop
    // measure against a reference this die was not trimmed for.
    const BIAS_REFERENCE: u8 = 12;
    regi2c::Register::new(regi2c::Block::BIAS, 0)
        .field(7, 4)
        .write(BIAS_REFERENCE);
    regi2c::Register::new(regi2c::Block::BIAS, 1)
        .field(3, 0)
        .write(BIAS_REFERENCE);
}

/// Drops the force overrides the reset values put on the power domains.
///
/// Every `PMU_POWER_PD_*_CNTL` register — the four HP domains, the LP
/// peripherals and the DC-DC switch — comes out of reset with
/// `FORCE_x_PU`, `FORCE_x_NO_RESET` and `FORCE_x_NO_ISO` set, i.e. with each
/// domain held powered, held out of reset and held non-isolated. Those
/// overrides win over the PMU state machine: a sleep whose `HP_SLEEP` state
/// asks for a domain to be powered down waits for a power-down that the force
/// bits never allow, so the machine stays in the switch state and the chip
/// neither sleeps nor wakes. ESP-IDF clears the same bits once at boot, in
/// `pmu_power_domain_force_default()`, which is why an IDF application never
/// runs into this.
fn release_power_domains(pmu: &pmu::RegisterBlock) {
    pmu.power_pd_top_cntl.write_bits(0);
    pmu.power_pd_cnnt_cntl.write_bits(0);
    pmu.power_pd_hpmem_cntl.write_bits(0);
    pmu.power_pd_lpperi_cntl.write_bits(0);
    pmu.power_dcdc_switch.write_bits(0);
    // SAFETY: a fixed MMIO register inside the block `pmu` points at.
    unsafe {
        let cpu = (pmu as *const _ as *mut u8).add(PMU_POWER_PD_HP_CPU_CNTL_OFFSET) as *mut u32;
        cpu.write_volatile(0);
    }
}

/// Hands the domain over to the external converter, as ESP-IDF's
/// `rtc_clk_init` does on every boot under "Switch to DCDC".
///
/// The PMU keeps a state for the supply it runs from, and the `HP_ACTIVE →
/// HP_SLEEP` transition starts from the converter. Reset leaves that state
/// alone — `PMU_DCM_CTRL.ON_REQ` is a write trigger that has to be raised
/// explicitly, and the regulator the die was trimmed for is not the voltage the
/// converter is asked for — so a sleep that cuts a domain enters the switching
/// state and never leaves it. This has to run before any sleep request.
fn switch_to_dcdc(pmu: &pmu::RegisterBlock) {
    // SAFETY: fixed MMIO registers inside the block `pmu` points at; the offsets
    // and bits come from the vendor header (`pmu_reg.h`).
    unsafe {
        let base = pmu as *const _ as *mut u8;
        let regulator0 = base.add(PMU_HP_ACTIVE_HP_REGULATOR0_OFFSET) as *mut u32;
        let dcm = base.add(PMU_DCM_CTRL_OFFSET) as *mut u32;

        // The converter is asked for at least the bias the regulator was
        // trimmed to, so the hand-over cannot sag.
        let trimmed = (regulator0.read_volatile() & HP_DBIAS_VOL_MASK) >> HP_DBIAS_VOL_SHIFT;
        let vset = trimmed.max(DCDC_ACTIVE_VSET);
        pmu.hp_active_bias.modify_bits(|v| {
            (v & !pmu::HpActiveBias::HP_ACTIVE_DCM_VSET_MASK)
                | (vset << pmu::HpActiveBias::HP_ACTIVE_DCM_VSET_OFFSET)
        });

        // The divider comes out of the loop while the converter is switched on,
        // or it regulates against the voltage left over from the last domain.
        dcm.write_volatile(dcm.read_volatile() | DCDC_FB_RES_FORCE_PD | DCDC_DONE_FORCE);
        let armed = dcm.read_volatile() & !(DCDC_REQ_MASK | DCDC_DONE_FORCE);
        dcm.write_volatile(armed | DCDC_ON_REQ);
        crate::delay::delay_us(DCDC_SETTLE_US);

        // SAFETY: `LP_SYS` is a fixed peripheral block; this picks the digital
        // feedback path over the analog one, as the vendor sequence does.
        (&*esp32p4_pac::LP_SYS::PTR).sys_ctrl.modify_bits(|v| {
            (v & !lp_sys::SysCtrl::LP_FIB_SEL_MASK)
                | (LP_FIB_SEL_SWITCH << lp_sys::SysCtrl::LP_FIB_SEL_OFFSET)
        });
        dcm.write_volatile(dcm.read_volatile() & !DCDC_FB_RES_FORCE_PD);
        crate::delay::delay_us(10);

        // ESP-IDF powers the regulator down at this point, leaving the converter
        // as the only supply. It stays on here: it regulates below the converter,
        // so it carries no current either way, and a board whose converter is not
        // actually feeding the rail would not survive the hand-over.
    }
}

/// Raises the sleep request and blocks until the PMU is back in `HP_ACTIVE`.
///
/// Runs from RAM: from the first store below until the PMU has switched back,
/// the core has no clock, so an instruction fetched from flash would never
/// arrive.
#[ramfunc]
fn enter_sleep(pmu: &pmu::RegisterBlock) -> (Wakeup, u32) {
    request_sleep(pmu);

    // The core stops here and starts again when the PMU reports either a
    // wake-up or a rejected request.
    loop {
        let raw = pmu.int_raw.read_bits();
        if raw & (pmu::IntRaw::SOC_WAKEUP_INT_RAW | pmu::IntRaw::SOC_SLEEP_REJECT_INT_RAW) != 0 {
            return (release_sleep(pmu), raw);
        }
        core::hint::spin_loop();
    }
}

/// Requests the sleep and parks the core, all of it from RAM.
///
/// `deep_sleep` hands over here before the request is raised: the state machine
/// starts switching clocks and power domains on that store, and an instruction
/// fetched from flash in the window that follows would wait for a bus the
/// machine is taking down.
#[ramfunc]
fn enter_deep_sleep(pmu: &pmu::RegisterBlock) -> ! {
    inform_deep_sleep_wake();
    request_sleep(pmu);
    stopped()
}

/// Tells the ROM that the coming boot is a deep-sleep wake.
///
/// `LP_SYS.LP_STORE8[0]` is the `RTC_SLEEP_MODE` bit ESP-IDF writes through
/// `lp_aon_hal_inform_wakeup_type`. The ROM reads it after the reset a wake
/// produces, and uses it to pick the deep-sleep path — power the HP domain back
/// up and restore the PMU — instead of the light-sleep resume path, which would
/// jump back into a caller whose memory the sleep has already taken away.
#[ramfunc]
fn inform_deep_sleep_wake() {
    lp_store8().modify_bits(|v| v | 1);
}

/// `LP_SYS.LP_STORE8`, the byte a boot's state is passed in.
///
/// It lives in the always-on domain, so a sleep does not clear it: the ROM reads
/// it after the wake to tell a deep-sleep wake from a cold start, and this
/// driver reads it to restore what the sleep switched off. It is in RAM because
/// [`inform_deep_sleep_wake`] runs after the request is out, when the flash cache
/// is gone.
#[ramfunc]
fn lp_store8() -> &'static lp_sys::LpStore8 {
    &unsafe { &*esp32p4_pac::LP_SYS::PTR }.lp_store8
}

/// Powers the PSRAM's channel again if the sleep before this boot cut it.
///
/// The channel's voltage, owner and delays are still where the previous session
/// left them — only `XPD` was cleared — so setting the enable bit restores the
/// supply the memory was configured for. ESP-IDF's bootloader and PSRAM bring-up
/// do the same through `esp_ldo_acquire_channel`.
fn restore_psram_supply(pmu: &pmu::RegisterBlock) {
    if lp_store8().read_bits() & PSRAM_RAIL_CUT == 0 {
        return;
    }
    pmu.ext_ldo_p10p1a.set_0p1a_xpd_1();
    // Cleared after the enable so a boot that dies in between retries.
    lp_store8().modify_bits(|v| v & !PSRAM_RAIL_CUT);
}

/// Parks the core in RAM until the state machine cuts its domain.
///
/// The request above may put the chip through `HP_SLEEP` first, where the flash
/// cache is gone; fetching from flash in that window would hang the bus the
/// state machine is waiting on.
#[ramfunc]
fn stopped() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Switches the pads to their sleep configuration and asks the PMU to start.
#[ramfunc]
fn request_sleep(pmu: &pmu::RegisterBlock) {
    // The pads go to their sleep configuration before the state machine starts.
    // The PMU does the same thing one step later; doing it first keeps them from
    // glitching in between.
    pmu.imm_pad_hold_all
        .modify_bits(|v| v | pmu::ImmPadHoldAll::TIE_HIGH_PAD_SLP_SEL);
    pmu.slp_wakeup_cntl0
        .modify_bits(|v| v | pmu::SlpWakeupCntl0::SLEEP_REQ);
}

/// Puts the pads back to their active configuration and reports why the sleep
/// ended.
#[ramfunc]
fn release_sleep(pmu: &pmu::RegisterBlock) -> Wakeup {
    pmu.imm_pad_hold_all
        .modify_bits(|v| v | pmu::ImmPadHoldAll::TIE_LOW_PAD_SLP_SEL);
    Wakeup(pmu.slp_wakeup_status0.read_bits() & pmu::SlpWakeupStatus0::WAKEUP_CAUSE_MASK)
}
