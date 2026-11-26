//! HP-side control of the LP core.
//!
//! The HP core owns the lifecycle: it stops the LP core, clears LP SRAM, copies
//! a flat image, points `LP_CORE_BOOT_ADDR` at the reset vector and wakes the
//! core through the PMU. The LP image then publishes itself in the shared
//! window ([`crate::abi::LpShared`]); [`LpCore::start`] waits for that handshake
//! and reports a fault instead of a silence.
//!
//! ```ignore
//! let mut lp = LpCore::init(dp.LP_PERI, dp.LP_SYS, dp.PMU, &dp.LP_AON_CLKRST, Config::default());
//! lp.load_elf(include_bytes!("../my-lp-image.elf")).unwrap();
//! lp.start().unwrap();
//! ```
//!
//! The LP core must be driven from core 0, so it is unambiguous which core owns
//! the PMU sequence.

use esp32p4_pac::{LP_PERI, LP_SYS, PMU, lp_aon_clkrst, lp_peri};

use crate::abi::{
    LP_IMAGE_BASE, LP_IMAGE_RESET_VECTOR, LP_MAX_IMAGE_LEN, LP_SHARED_ADDR, LP_SRAM_SIZE, LpShared,
    LpState,
};
use crate::regs::mailbox;

/// Wakeup-source bit for "the HP core asked for it" (`PMU_LP_CPU_WAKEUP_EN`).
pub const WAKEUP_HP_CPU: u32 = 1 << 22;

/// How long [`LpCore::start`] waits for the image to publish itself.
const START_SPIN_LIMIT: u32 = 5_000_000;

/// Source of `LP_FAST_CLK`, which clocks the LP core while the chip is active.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LpClockSource {
    /// The internal fast RC oscillator, about 17.5 MHz.
    RcFast,
    /// `XTAL_CLK`, 40 MHz. The most predictable choice while the HP core runs.
    Xtal,
    /// `PLL_LP_CLK`, 8 MHz.
    PllLp,
}

impl LpClockSource {
    const fn select(self) -> u32 {
        match self {
            Self::RcFast => 0,
            Self::Xtal => 1,
            Self::PllLp => 2,
        }
    }

    /// Nominal frequency in hertz.
    pub const fn frequency_hz(self) -> u32 {
        match self {
            Self::RcFast => 17_500_000,
            Self::Xtal => 40_000_000,
            Self::PllLp => 8_000_000,
        }
    }
}

/// How the LP core is pointed at the image.
///
/// The TRM says the core starts fetching at "boot address + 0x80" while IDF's
/// direct-boot path writes the reset vector address itself. Both are offered so
/// the ambiguity can be settled on hardware; see `docs/lp-core.md` §2.2.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BootMode {
    /// Write the reset vector (`image base + 0x80`) to `LP_CORE_BOOT_ADDR`.
    ///
    /// This is what ESP-IDF's `skip_lp_rom_boot` path does.
    Direct,
    /// Write the image base and rely on the hardware adding `0x80`.
    BasePlusOffset,
    /// Boot the LP ROM, which then jumps to `image base + 0x80`.
    LpRom,
}

/// Bring-up options.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// `LP_FAST_CLK` source to select.
    pub clock: LpClockSource,
    /// How the core is pointed at the image.
    pub boot: BootMode,
    /// Leave the LP JTAG debug module enabled.
    pub debug: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            clock: LpClockSource::Xtal,
            boot: BootMode::Direct,
            debug: true,
        }
    }
}

/// State published by the LP image.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LpStatus {
    /// The image has not reached `main` yet.
    Booting,
    /// The main loop is running.
    Running,
    /// The image put the core to sleep.
    Sleeping,
    /// The image raised an exception.
    Fault,
    /// Nothing has been published (no image, or the core is stopped).
    Unknown,
}

/// An exception recorded by the LP image or by the PMU.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LpFault {
    /// `mcause` of the trap, or 0 when only the PMU saw the exception.
    pub cause: u32,
    /// `mepc` of the trap, or `LP_CPU_EXC_PC` when only the PMU saw it.
    pub pc: u32,
}

/// Errors returned by the loader.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// The image does not fit between the image base and the shared window.
    ImageTooLarge,
    /// The ELF could not be read, or loads outside the LP image window.
    BadElf,
    /// The LP core did not publish itself in time.
    StartTimeout,
    /// The LP core reported an exception.
    Fault(LpFault),
}

/// Controller for the LP core.
pub struct LpCore<'a> {
    lp_peri: LP_PERI,
    lp_sys: LP_SYS,
    pmu: PMU,
    lp_clkrst: &'a lp_aon_clkrst::RegisterBlock,
    config: Config,
}

impl<'a> LpCore<'a> {
    /// Take the peripherals that drive the LP core and bring it out of reset.
    ///
    /// `lp_clkrst` is the LP/always-on clock block, which the `ClockTree`
    /// already owns; pass `clocks.lp()`. The PMU and `LP_SYS` are shared with
    /// the HP-core bring-up in `esp32p4-hal::multicore`, so finish that first and
    /// hand the peripherals back with `Multicore::release` if both are needed.
    pub fn init(
        lp_peri: LP_PERI,
        lp_sys: LP_SYS,
        pmu: PMU,
        lp_clkrst: &'a lp_aon_clkrst::RegisterBlock,
        config: Config,
    ) -> Self {
        let this = Self {
            lp_peri,
            lp_sys,
            pmu,
            lp_clkrst,
            config,
        };
        this.prepare_clock();
        this.release_reset();
        this
    }

    /// Select the LP clock source, force it on and ungate LP SRAM.
    fn prepare_clock(&self) {
        let clk = &self.lp_clkrst.lp_aonclkrst_lp_clk_en;
        match self.config.clock {
            LpClockSource::RcFast => clk.set_lp_aonclkrst_fosc_clk_force_on(),
            LpClockSource::Xtal => clk.set_lp_aonclkrst_xtal_clk_force_on(),
            LpClockSource::PllLp => clk.set_lp_aonclkrst_pll8m_clk_force_on(),
        }
        clk.set_lp_aonclkrst_ck_en_lp_ram();
        self.lp_clkrst
            .lp_aonclkrst_lpmem_force
            .set_lp_aonclkrst_lpmem_clk_force_on();
        self.lp_clkrst
            .lp_aonclkrst_lp_clk_conf
            .write_lp_aonclkrst_fast_clk_sel(self.config.clock.select());

        // Neither LP SRAM nor the LP mailbox is held in reset once we own them.
        let rst = &self.lp_clkrst.lp_aonclkrst_lp_rst_en;
        rst.clr_lp_aonclkrst_rst_en_lp_ram();
        rst.clr_lp_aonclkrst_rst_en_lp_mailbox();
    }

    /// Open the LP core clock gate and pulse its reset.
    fn release_reset(&self) {
        self.lp_peri.clk_en.set_ck_en_lp_core();
        self.lp_peri.clk_en.set_ck_en_lp_intr();
        if self.config.debug {
            self.lp_peri.cpu.clr_lpcore_dbgm_unavailable();
        }
        self.hold_in_reset();
        self.release_reset_line();
    }

    /// Assert the LP core reset so it cannot execute while its memory changes.
    fn hold_in_reset(&self) {
        // `RST_EN_LP_CORE` is write-only, so there is no clear accessor. At
        // bring-up no other LP peripheral is held in reset, which makes the
        // whole-register writes below the intended values.
        self.lp_peri
            .reset_en
            .write_val(lp_peri::ResetEnVal::from_bits(
                lp_peri::ResetEn::RST_EN_LP_CORE,
            ));
    }

    /// Release the LP core reset.
    fn release_reset_line(&self) {
        self.lp_peri
            .reset_en
            .write_val(lp_peri::ResetEnVal::from_bits(0));
    }

    /// Drop a stale reset cause so the next one is not masked.
    fn clear_reset_cause(&self) {
        let cause = &self.lp_clkrst.lp_aonclkrst_reset_cause;
        cause.trigger_lp_aonclkrst_lpcore_reset_flag_clr();
        cause.trigger_lp_aonclkrst_lpcore_reset_cause_clr();
    }

    /// Stop the LP core, clear LP SRAM and copy a flat image in.
    ///
    /// `image` starts at [`LP_IMAGE_BASE`], so its reset vector must be at
    /// offset `0x80`. Link firmware with `esp32p4-lp/lp-link.x`, or use
    /// [`load_elf`](Self::load_elf) to load the linked ELF directly.
    pub fn load(&mut self, image: &[u8]) -> Result<(), Error> {
        if image.len() > LP_MAX_IMAGE_LEN {
            return Err(Error::ImageTooLarge);
        }

        self.prepare_load();
        copy_bytes(LP_IMAGE_BASE, image);
        self.release_reset_line();
        Ok(())
    }

    /// Stop the LP core, clear LP SRAM and copy an ELF image in.
    ///
    /// Only `SHF_ALLOC` sections are copied; `.bss` is already zero because the
    /// whole SRAM is cleared first. This is the easiest way to ship LP firmware:
    /// `include_bytes!` the ELF the linker produced.
    pub fn load_elf(&mut self, elf: &[u8]) -> Result<(), Error> {
        self.prepare_load();
        let result = crate::elf::for_each_section(elf, |addr, bytes| {
            copy_bytes(addr as usize, bytes);
        });
        self.release_reset_line();
        result.map_err(|_| Error::BadElf)
    }

    /// Stop the core, hold it in reset and clear LP SRAM.
    fn prepare_load(&mut self) {
        // Rewriting the memory a core is executing from is not safe even if it
        // is about to sleep.
        self.stop();
        self.hold_in_reset();

        // LP SRAM is plain SRAM for the HP core: no cache in the way.
        let base = LP_IMAGE_BASE as *mut u32;
        for word in 0..LP_SRAM_SIZE / 4 {
            // SAFETY: LP SRAM is mapped and exclusively owned by this loader.
            unsafe { base.add(word).write_volatile(0) };
        }
    }

    /// Point the core at the image and wake it, then wait for its handshake.
    ///
    /// Returns [`Error::Fault`] when the LP image traps during bring-up and
    /// [`Error::StartTimeout`] when it never publishes itself.
    pub fn start(&mut self) -> Result<(), Error> {
        // Drop the record of the previous run so `reset_cause()` afterwards
        // describes this boot.
        self.clear_reset_cause();
        self.pmu.lp_cpu_pwr0.set_lp_cpu_slp_stall_en();
        self.pmu.lp_cpu_pwr0.set_lp_cpu_slp_reset_en();
        self.pmu.lp_cpu_pwr2.write_lp_cpu_wakeup_en(WAKEUP_HP_CPU);

        match self.config.boot {
            BootMode::Direct => self
                .lp_sys
                .lp_core_boot_addr
                .write_lp_cpu_boot_addr(LP_IMAGE_RESET_VECTOR as u32),
            BootMode::BasePlusOffset => self
                .lp_sys
                .lp_core_boot_addr
                .write_lp_cpu_boot_addr(LP_IMAGE_BASE as u32),
            BootMode::LpRom => {
                self.lp_sys
                    .lp_core_boot_addr
                    .write_lp_cpu_boot_addr(0x5010_0000);
                self.lp_sys
                    .boot_addr_hp_lp
                    .write_boot_addr_hp_lp(LP_IMAGE_RESET_VECTOR as u32);
            }
        }

        self.pmu.hp_int_clr.trigger_lp_cpu_exc_int_clr();
        self.pmu.hp_lp_cpu_comm.trigger_hp_trigger_lp();

        let shared = LpShared::handle();
        for _ in 0..START_SPIN_LIMIT {
            if let Some(fault) = self.fault() {
                return Err(Error::Fault(fault));
            }
            if shared.is_ready() {
                // Now that the core has run once, stop masking the PMU reset
                // cause so the next reset reports `0x0a` instead of `0x01`.
                self.lp_clkrst
                    .lp_aonclkrst_reset_cause
                    .clr_lp_aonclkrst_lpcore_reset_cause_pmu_lp_cpu_mask();
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err(Error::StartTimeout)
    }

    /// Ask the PMU to put the LP core to sleep.
    ///
    /// The HP core owns this transition, so it also publishes the resulting
    /// state: a sleeping core cannot write to the shared window.
    pub fn stop(&mut self) {
        self.pmu.lp_cpu_pwr2.write_lp_cpu_wakeup_en(0);
        self.pmu.lp_cpu_pwr1.trigger_lp_cpu_sleep_req();
        let shared = LpShared::handle();
        if shared.magic() == crate::abi::LP_MAGIC {
            shared.set_state(LpState::Sleeping);
        }
    }

    /// The state the LP image last published.
    ///
    /// [`LpCore::stop`] publishes `Sleeping` because a sleeping core cannot
    /// write to the shared window itself.
    pub fn status(&self) -> LpStatus {
        let shared = LpShared::handle();
        if shared.magic() != crate::abi::LP_MAGIC {
            return LpStatus::Unknown;
        }
        match shared.decoded_state() {
            Some(LpState::Boot) => LpStatus::Booting,
            Some(LpState::Running) => LpStatus::Running,
            Some(LpState::Sleeping) => LpStatus::Sleeping,
            Some(LpState::Fault) => LpStatus::Fault,
            None => LpStatus::Unknown,
        }
    }

    /// The exception recorded by the image or by the PMU, if any.
    pub fn fault(&self) -> Option<LpFault> {
        let shared = LpShared::handle();
        if shared.state() == LpState::Fault as u32 {
            return Some(LpFault {
                cause: shared.fault_cause(),
                pc: shared.fault_pc(),
            });
        }
        if self.pmu.int_raw.lp_cpu_exc_int_raw() {
            return Some(LpFault {
                cause: 0,
                pc: self.lp_sys.lp_cpu_exc_pc.lp_cpu_exc_pc(),
            });
        }
        None
    }

    /// Drop the PMU's latched LP exception.
    pub fn clear_fault(&self) {
        self.pmu.hp_int_clr.trigger_lp_cpu_exc_int_clr();
    }

    /// The raw `LPCORE_RESET_CAUSE` code.
    ///
    /// `0x01` is a chip reset, `0x0a` a PMU LP CPU reset, `0x14` a software
    /// reset through `LP_PERI.RST_EN_LP_CORE`.
    pub fn reset_cause(&self) -> u32 {
        self.lp_clkrst
            .lp_aonclkrst_reset_cause
            .lp_aonclkrst_lpcore_reset_cause()
    }

    /// Whether a reset has been recorded for the LP core.
    ///
    /// The flag is latched, so this is history rather than "is in reset right
    /// now": the PMU wake sequence releases the core and still leaves it set.
    pub fn reset_recorded(&self) -> bool {
        self.lp_clkrst
            .lp_aonclkrst_reset_cause
            .lp_aonclkrst_lpcore_reset_flag()
    }

    /// The shared window, for heartbeats and data exchange.
    pub fn shared(&self) -> LpShared {
        LpShared::handle()
    }

    /// Give the peripherals back.
    pub fn release(self) -> (LP_PERI, LP_SYS, PMU) {
        (self.lp_peri, self.lp_sys, self.pmu)
    }
}

/// Copy `bytes` to LP SRAM at `address`.
fn copy_bytes(address: usize, bytes: &[u8]) {
    let dst = address as *mut u8;
    for (offset, byte) in bytes.iter().enumerate() {
        // SAFETY: callers only pass ranges inside LP SRAM.
        unsafe { dst.add(offset).write_volatile(*byte) };
    }
}

/// HP-side view of the LP mailbox.
///
/// Writing message `n` raises raw bit `n` in both cores' banks; the HP core
/// enables and clears the messages the LP core sends (by convention message 1 is
/// the reply and message 2 an event).
pub struct LpMailbox {
    regs: &'static crate::regs::MailboxBlock,
}

impl LpMailbox {
    /// Gate the mailbox clock on.
    ///
    /// [`LpCore::init`] already released the block from reset; calling this
    /// after it is enough.
    pub fn init() -> Self {
        let regs = mailbox();
        regs.reg_clk_en.set(1);
        Self { regs }
    }

    /// Write message `index`.
    pub fn send(&self, index: usize, value: u32) {
        assert!(index < self.regs.message.len(), "no such mailbox message");
        self.regs.message[index].write(value);
    }

    /// Read message `index`.
    pub fn receive(&self, index: usize) -> u32 {
        assert!(index < self.regs.message.len(), "no such mailbox message");
        self.regs.message[index].read()
    }

    /// Messages waiting for the HP core.
    pub fn pending(&self) -> u16 {
        self.regs.hp_int_raw.read() as u16
    }

    /// Messages waiting for the LP core.
    pub fn pending_lp(&self) -> u16 {
        self.regs.lp_int_raw.read() as u16
    }

    /// Clear HP-side raw bits.
    pub fn clear(&self, mask: u16) {
        self.regs.hp_int_clr.write(mask as u32);
    }

    /// Clear LP-side raw bits.
    pub fn clear_lp(&self, mask: u16) {
        self.regs.lp_int_clr.write(mask as u32);
    }

    /// Enable HP-side interrupt bits.
    pub fn enable(&self, mask: u16) {
        self.regs.hp_int_ena.set(mask as u32);
    }

    /// Enable LP-side interrupt bits.
    pub fn enable_lp(&self, mask: u16) {
        self.regs.lp_int_ena.set(mask as u32);
    }
}

/// The shared window address, re-exported for examples.
pub const SHARED_ADDR: usize = LP_SHARED_ADDR;
