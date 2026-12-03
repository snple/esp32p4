//! The PVT monitor: what the die says about its own process, voltage and
//! temperature.
//!
//! The block measures delay chains against a reference and can, on its own,
//! steer the core bias (`DIG_REGULATOR0_DBIAS_SEL`). Two halves:
//!
//! - [`Pvt::enable_monitor`] starts the clocks the block needs and enables the
//!   measurement cell. No voltage changes.
//! - [`Pvt::enable_auto_dbias`] hands the bias over to the loop, which then
//!   adjusts it as the die heats up or cools down. **This changes the core
//!   voltage**: the loop is what ESP-IDF runs by default (`ESP_ENABLE_PVT`), and
//!   the constants below are its, but the hand-over has its own regression in
//!   `docs/roadmap.md`.
//!
//! The loop only exists on block version 2 and later (and not on the v1.0
//! layout), which [`Pvt::enable_auto_dbias`] checks and reports rather than
//! pretending to have done.
//!
//! **On this board the loop can measure but not steer.** [`Pmu::init`] hands the
//! HP domain to the board's external DC-DC converter (`switch_to_dcdc`), which
//! leaves the *internal* HP regulator off
//! (`HP_ACTIVE_HP_REGULATOR_XPD = 0`) — and that regulator is the one the loop
//! adjusts. Measured: the loop's *measurement* is fine on either supply, because
//! the cell sits in the domain and sees whatever feeds it, so with the loop
//! running on the converter it holds `HP_DBIAS_VOL` at the converter's own
//! setting (`27`) and never moves it. [`Pvt::enable_auto_dbias`] checks the
//! regulator and reports [`AutoDbiasError::InternalRegulatorOff`];
//! [`Pmu::run_from_internal_regulator`](crate::pmu::Pmu::run_from_internal_regulator)
//! is how to give the loop something to steer, and
//! [`Pvt::enable_auto_dbias_unchecked`] runs the sequence without the checks.
//!
//! `HP_DBIAS_VOL` is the bias *applied*, whoever applies it: `27` is the
//! converter's setting, `24` the regulator's active setting and higher values
//! are the regulator being pushed by a loop that thinks the rail is low.
//!
//! ```ignore
//! let pvt = Pvt::init(dp.PVT, &dp.HP_SYS_CLKRST);
//! pvt.enable_monitor();
//! ```

use esp32p4_pac::{HP_SYS_CLKRST, PVT, hp_sys_clkrst, pmu, pvt};

use crate::efuse::Efuse;
use crate::pmu::Pmu;
use crate::regi2c;

/// The PVT controller.
pub struct Pvt<'d> {
    pvt: PVT,
    clkrst: &'d HP_SYS_CLKRST,
}

impl<'d> Pvt<'d> {
    /// Takes the block. Nothing is written to the hardware.
    pub fn init(pvt: PVT, clkrst: &'d HP_SYS_CLKRST) -> Self {
        Self { pvt, clkrst }
    }

    /// Starts the monitor: its reference and peripheral clocks, a soft reset to
    /// put the channel configuration in a known state, and the measurement cell.
    ///
    /// The bias stays under software control — nothing here changes a voltage.
    /// Measured on the board: with the monitor running a deep sleep still wakes
    /// on its timer (`wake cause 0x2000`).
    pub fn enable_monitor(&self) {
        let clkrst = self.clkrst;
        clkrst
            .ref_clk_ctrl2
            .modify_bits(|v| v | hp_sys_clkrst::RefClkCtrl2::REG_REF_160M_CLK_EN);
        clkrst
            .soc_clk_ctrl1
            .modify_bits(|v| v | hp_sys_clkrst::SocClkCtrl1::REG_PVT_SYS_CLK_EN);
        // Both dividers take `PVT_CLK_DIV` itself, not one less: the reset value
        // is 0 and ESP-IDF writes 1 (`PVT_CLK_DIV`). The delay chain counts
        // cycles of this clock, so getting the divider wrong moves the count
        // away from the thresholds the loop compares against.
        clkrst.peri_clk_ctrl24.modify_bits(|v| {
            (v & !hp_sys_clkrst::PeriClkCtrl24::REG_PVT_CLK_DIV_NUM_MASK)
                | (PVT_CLK_DIV << hp_sys_clkrst::PeriClkCtrl24::REG_PVT_CLK_DIV_NUM_OFFSET)
                | hp_sys_clkrst::PeriClkCtrl24::REG_PVT_CLK_EN
        });
        clkrst.peri_clk_ctrl25.modify_bits(|v| {
            (v & !hp_sys_clkrst::PeriClkCtrl25::REG_PVT_PERI_GROUP_CLK_DIV_NUM_MASK)
                | (PVT_CLK_DIV
                    << hp_sys_clkrst::PeriClkCtrl25::REG_PVT_PERI_GROUP_CLK_DIV_NUM_OFFSET)
                | hp_sys_clkrst::PeriClkCtrl25::REG_PVT_PERI_GROUP4_CLK_EN
        });

        // The monitor does not reset itself, and the channel registers would
        // otherwise keep whatever a previous session left.
        clkrst
            .hp_rst_en0
            .modify_bits(|v| v | hp_sys_clkrst::HpRstEn0::REG_RST_EN_PVT_PERI_GROUP4);
        clkrst
            .hp_rst_en0
            .modify_bits(|v| v & !hp_sys_clkrst::HpRstEn0::REG_RST_EN_PVT_PERI_GROUP4);

        self.pvt
            .clk_cfg
            .modify_bits(|v| v | pvt::ClkCfg::MONITOR_CLK_PVT_EN);
        // The cell the auto-bias loop steers: once enabled it cannot be closed
        // again without losing the reading.
        self.pvt
            .comb_pd_site3_unit0_vt1_conf1
            .modify_bits(|v| v | pvt::CombPdSite3Unit0Vt1Conf1::MONITOR_EN_VT1_PD_SITE3_UNIT0);
        crate::delay::delay_us(10);
    }

    /// Whether the monitor's clock is running.
    pub fn monitor_enabled(&self) -> bool {
        self.pvt.clk_cfg.read_bits() & pvt::ClkCfg::MONITOR_CLK_PVT_EN != 0
    }

    /// Hands the core bias to the PVT loop, which then keeps it adjusted.
    ///
    /// The sequence is ESP-IDF's (`pvt_dig_dbias_init`, `pvt_ctrl_config`,
    /// `pvt_auto_dbias_config`) with the P4 constants it ships, and the eFuse
    /// gap between the HP and LP rails read from the die. It ends with the loop
    /// running against this die's measured process corner.
    ///
    /// **This changes the core voltage** — on the rail the internal HP
    /// regulator supplies. It is what an ESP-IDF application does on every
    /// boot, but a board that does not tolerate the loop's adjustment can end
    /// up unstable rather than merely mis-tuned, so the hand-over is a call the
    /// application makes, not something [`Pmu::init`] does behind its back.
    /// [`disable_auto_dbias`](Self::disable_auto_dbias) puts the bias back under
    /// software control.
    ///
    /// It refuses with [`AutoDbiasError::InternalRegulatorOff`] when that
    /// regulator is off, which is the case on a board running from an external
    /// converter: the loop would then steer nothing. Hand the domain over with
    /// [`Pmu::run_from_internal_regulator`](crate::pmu::Pmu::run_from_internal_regulator)
    /// first — with the CPU clocked down, as that call's docs say. Measured with
    /// the domain on the regulator: the loop engages and holds `HP_DBIAS_VOL` at
    /// the `24` the regulator was set to.
    ///
    /// The blocks have to be those the application owns: `pmu` for the bias
    /// registers, `efuse` for the block version and the rail gap.
    pub fn enable_auto_dbias(&self, pmu: &Pmu<'_>, efuse: &Efuse) -> Result<(), AutoDbiasError> {
        self.check_supported(pmu, efuse)?;
        self.engage(pmu, efuse);
        Ok(())
    }

    /// Runs the same sequence without the checks
    /// [`enable_auto_dbias`](Self::enable_auto_dbias) makes.
    ///
    /// On this board, whose HP domain is supplied by the converter, the loop has
    /// nothing to steer: it reads the rail correctly and then finds the bias
    /// already at the converter's setting, so it does not move it (see the
    /// module docs).
    pub fn enable_auto_dbias_unchecked(&self, pmu: &Pmu<'_>, efuse: &Efuse) {
        self.engage(pmu, efuse);
    }

    /// Whether the auto-bias loop can do anything on this die and this supply.
    fn check_supported(&self, pmu: &Pmu<'_>, efuse: &Efuse) -> Result<(), AutoDbiasError> {
        let block = efuse.block_version();
        // ESP-IDF's `pvt_auto_dbias_enable` gate: the loop exists from block
        // version 2, and the v1.0 layout (`100`) does not have it.
        if block.revision() < 2 || block.revision() == 100 {
            return Err(AutoDbiasError::UnsupportedBlockVersion(block));
        }
        // The loop adjusts the *internal* HP regulator's bias. With the domain
        // handed to the external converter that regulator is off, so the loop
        // would have no authority over the rail it measures: it settles on the
        // converter's own setting and never corrects anything (measured: holds
        // `27` while the loop runs).
        let regulator = &pmu.regs().hp_active_hp_regulator0;
        if regulator.read_bits() & pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_XPD == 0 {
            return Err(AutoDbiasError::InternalRegulatorOff);
        }
        Ok(())
    }

    /// The register sequence itself.
    fn engage(&self, pmu: &Pmu<'_>, efuse: &Efuse) {
        // 1. Synchronise the bias generator with the register value. The PMU
        //    comes out of reset with `DIG_DBIAS_INIT` set and the software
        //    selection on; clearing the selection is what hands the loop the
        //    send-off.
        let regulator = &pmu.regs().hp_active_hp_regulator0;
        regulator.modify_bits(|v| v | pmu::HpActiveHpRegulator0::DIG_DBIAS_INIT);
        regulator.modify_bits(|v| v & !pmu::HpActiveHpRegulator0::DIG_DBIAS_INIT);
        regulator.modify_bits(|v| v & !pmu::HpActiveHpRegulator0::DIG_REGULATOR0_DBIAS_SEL);

        // 2. The analogue reference the loop compares against. ESP-IDF writes
        //    the same two fields right after `pmu_init` (`REGI2C_WRITE_MASK` on
        //    `I2C_BIAS_DREG_1P1` and `..._PVT`), and without them the loop
        //    measures against a reference that is not the one this die was
        //    trimmed for: on the board it drove the bias to the top of its range
        //    and left it there.
        const BIAS_REFERENCE: u8 = 12;
        regi2c::Register::new(regi2c::Block::BIAS, 0)
            .field(7, 4)
            .write(BIAS_REFERENCE);
        regi2c::Register::new(regi2c::Block::BIAS, 1)
            .field(3, 0)
            .write(BIAS_REFERENCE);

        // 3. Clocks, soft reset and the measurement cell.
        self.enable_monitor();

        // 4. The loop's own configuration.
        let pvt = &self.pvt;
        // The timer is stopped while its target and the commands are rewritten.
        pvt.dbias_timer.clr_timer_en();
        pvt.comb_pd_site3_unit0_vt1_conf2
            .write_monitor_edg_mod_vt1_pd_site3_unit0(EDGE_MODE);
        // The two delay-chain thresholds: above the first the bias is too high,
        // below the second it is too low.
        let (high, low) = if efuse.chip_version().major() >= 3 {
            (DELAY_LIMIT_HIGH_REV3, DELAY_LIMIT_LOW_REV3)
        } else {
            (DELAY_LIMIT_HIGH_REV2, DELAY_LIMIT_LOW_REV2)
        };
        pvt.comb_pd_site3_unit0_vt1_conf1
            .write_delay_limit_vt1_pd_site3_unit0(high);
        pvt.comb_pd_site3_unit1_vt1_conf1
            .write_delay_limit_vt1_pd_site3_unit1(low);
        // Which monitor cells the loop watches, and the two options that go
        // with them: channel 2 sets how far off the bias has to be before the
        // loop moves, so the regulation is not twitchy.
        pvt.dbias_channel_sel0
            .write_dbias_channel0_sel(CHANNEL0_SEL);
        pvt.dbias_channel_sel0
            .write_dbias_channel1_sel(CHANNEL1_SEL);
        pvt.dbias_channel0_sel
            .write_dbias_channel0_cfg(CHANNEL0_CFG);
        pvt.dbias_channel1_sel
            .write_dbias_channel1_cfg(CHANNEL1_CFG);
        pvt.dbias_channel2_sel
            .write_dbias_channel2_cfg(CHANNEL2_CFG);
        // Steps, and the gap between the HP and LP rails this die was trimmed
        // for.
        let gap = efuse.lp_dcdc_dbias_vol_gap();
        let offset = hp_lp_gap(gap);
        let flag = u32::from(offset >> 4) & 1;
        let value = u32::from(offset & 0xf);
        pvt.dbias_cmd0
            .write_dbias_cmd0((flag << 16) | (value << 11) | CMD0);
        pvt.dbias_cmd1
            .write_dbias_cmd1((flag << 16) | (value << 11) | CMD1);
        pvt.dbias_cmd2
            .write_dbias_cmd2((flag << 16) | (value << 11) | CMD2);
        // How often the loop re-measures.
        pvt.dbias_timer.write_timer_target(TIMER_TARGET);
        crate::delay::delay_us(10);
        pvt.dbias_timer.set_timer_en();
        crate::delay::delay_us(40);
    }

    /// Stops the loop and puts the bias back under software control, at the
    /// value the PMU driver uses while the chip is awake.
    pub fn disable_auto_dbias(&self, pmu: &Pmu<'_>) {
        self.restore_software_dbias(pmu);
    }

    /// Stops the loop, hands the bias back to the PMU and sets the awake value.
    fn restore_software_dbias(&self, pmu: &Pmu<'_>) {
        let pvt = &self.pvt;
        pvt.dbias_timer.clr_timer_en();
        // The cell stays enabled: clearing `MONITOR_EN` and setting it again can
        // pin the reading at 0xff (ESP-IDF leaves it too).
        pvt.clk_cfg
            .modify_bits(|v| v & !pvt::ClkCfg::MONITOR_CLK_PVT_EN);
        self.clkrst
            .peri_clk_ctrl25
            .modify_bits(|v| v & !hp_sys_clkrst::PeriClkCtrl25::REG_PVT_PERI_GROUP4_CLK_EN);
        self.clkrst
            .peri_clk_ctrl24
            .modify_bits(|v| v & !hp_sys_clkrst::PeriClkCtrl24::REG_PVT_CLK_EN);
        self.clkrst
            .soc_clk_ctrl1
            .modify_bits(|v| v & !hp_sys_clkrst::SocClkCtrl1::REG_PVT_SYS_CLK_EN);

        let regulator = &pmu.regs().hp_active_hp_regulator0;
        regulator.modify_bits(|v| {
            (v & !pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_MASK)
                | (crate::pmu::HP_ACTIVE_DBIAS
                    << pmu::HpActiveHpRegulator0::HP_ACTIVE_HP_REGULATOR_DBIAS_OFFSET)
        });
        regulator.modify_bits(|v| v | pmu::HpActiveHpRegulator0::DIG_REGULATOR0_DBIAS_SEL);
        // `HP_DBIAS_VOL` is what the regulator is *producing*, and it only
        // follows the gear when `DIG_DBIAS_INIT` is pulsed — without this the
        // value the loop left behind stays applied even though software owns
        // the bias again (measured: still 31 with `DIG_DBIAS` back at 24).
        regulator.modify_bits(|v| v | pmu::HpActiveHpRegulator0::DIG_DBIAS_INIT);
        regulator.modify_bits(|v| v & !pmu::HpActiveHpRegulator0::DIG_DBIAS_INIT);
    }

    /// What currently drives the core bias, and the bias value itself.
    ///
    /// `dbias` is the bias the HP domain is running at (bits [13:9] of
    /// `HP_ACTIVE_HP_REGULATOR0`, read-only): `27` while the board's converter
    /// carries it, which is that converter's own setting, and the regulator's
    /// value once [`Pmu::run_from_internal_regulator`](crate::pmu::Pmu::run_from_internal_regulator)
    /// hands the domain over. Once the loop owns it and has a rail to steer,
    /// the value moves on its own as the die's corner changes — that movement
    /// is the loop working.
    pub fn dbias(&self, pmu: &Pmu<'_>) -> DbiasState {
        let regulator = &pmu.regs().hp_active_hp_regulator0;
        let raw = regulator.read_bits();
        DbiasState {
            source: if raw & pmu::HpActiveHpRegulator0::DIG_REGULATOR0_DBIAS_SEL != 0 {
                DbiasSource::Software
            } else {
                DbiasSource::Pvt
            },
            dbias: (raw & pmu::HpActiveHpRegulator0::HP_DBIAS_VOL_MASK)
                >> pmu::HpActiveHpRegulator0::HP_DBIAS_VOL_OFFSET,
            timer_running: self.pvt.dbias_timer.read_bits() & pvt::DbiasTimer::TIMER_EN != 0,
        }
    }
}

/// Why [`Pvt::enable_auto_dbias`] did nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum AutoDbiasError {
    /// The die predates the auto-bias loop (ESP-IDF only runs it from block
    /// version 2, and not on the v1.0 layout).
    UnsupportedBlockVersion(crate::efuse::ChipVersion),
    /// The HP domain is not supplied by the internal regulator, which is the
    /// one the loop adjusts: [`Pmu::init`] hands the domain to the external
    /// converter (`switch_to_dcdc`), and the regulator is off. Engaging the loop
    /// then steers nothing and its bias reading ramps to the top of its range.
    InternalRegulatorOff,
}

/// Who drives the core bias.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DbiasSource {
    /// `DIG_REGULATOR0_DBIAS_SEL` is set: the PMU writes the bias.
    Software,
    /// The PVT loop owns the bias and adjusts it as the die changes.
    Pvt,
}

/// The core bias as the PMU sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DbiasState {
    /// Who owns the bias.
    pub source: DbiasSource,
    /// The bias the generator is applying (5 bits).
    pub dbias: u32,
    /// Whether the auto-bias timer is counting.
    pub timer_running: bool,
}

/// Edge mode the loop counts with (ESP-IDF `PVT_EDG_MODE`).
const EDGE_MODE: u32 = 1;
/// The PVT clock divider, written to both of the block's divider fields
/// (ESP-IDF `PVT_CLK_DIV`).
const PVT_CLK_DIV: u32 = 1;
/// Delay-chain thresholds on a v3 die (ESP-IDF `PVT_DELAY_NUM_*`).
const DELAY_LIMIT_HIGH_REV3: u32 = 160;
const DELAY_LIMIT_LOW_REV3: u32 = 153;
/// The same on an earlier die.
const DELAY_LIMIT_HIGH_REV2: u32 = 164;
const DELAY_LIMIT_LOW_REV2: u32 = 157;
/// Monitor cells the loop watches (`PVT_CHANNEL0/1_SEL`).
const CHANNEL0_SEL: u32 = 49;
const CHANNEL1_SEL: u32 = 53;
/// Their options, and channel 2's filter threshold (`PVT_CHANNEL0/1/2_CFG`).
const CHANNEL0_CFG: u32 = 0x11fff;
const CHANNEL1_CFG: u32 = 0x17fff;
const CHANNEL2_CFG: u32 = 0x10000;
/// Adjustment steps (`PVT_CMD0/1/2`).
const CMD0: u32 = 0x24;
const CMD1: u32 = 0x5;
const CMD2: u32 = 0x427;
/// Regulation period (`PVT_TARGET`).
const TIMER_TARGET: u32 = 0xffff;

/// The HP/LP rail gap, in the PVT command encoding.
///
/// `raw` is the eFuse field: bit 4 is the sign (1 = the LP rail sits lower),
/// bits [3:0] the magnitude, and the encoding subtracts 8 from it. A negative
/// value is stored as `16 - value`, and the flag bit is the sign of the stored
/// value — the same arithmetic as ESP-IDF's `get_lp_hp_gap`.
fn hp_lp_gap(raw: u32) -> u8 {
    let negative = raw & 0x10 != 0;
    let magnitude = (raw & 0xf) as i8;
    let gap = if negative { -magnitude } else { magnitude } - 8;
    let gap = gap.clamp(-15, 7);
    (if gap < 0 { 16 - gap } else { gap }) as u8
}
