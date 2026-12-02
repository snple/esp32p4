//! The PVT monitor: what the die says about its own process, voltage and
//! temperature.
//!
//! The block measures delay chains against a reference and can, on its own,
//! steer the core bias (`DIG_REGULATOR0_DBIAS_SEL`). Only the measuring half is
//! exposed here: [`Pvt::enable_monitor`] starts the clocks the block needs and
//! enables the measurement cell, but leaves the bias where the PMU driver put
//! it. Handing the bias over changes the core voltage, so it is a separate step
//! with its own regression (see `docs/roadmap.md`, `pmu` → PVT).
//!
//! ESP-IDF does enable the auto-bias by default (`ESP_ENABLE_PVT`), which is why
//! this is a gap rather than an extra: the sequence it runs is recorded in the
//! roadmap, down to the eFuse-derived HP/LP gap that is still missing here.
//!
//! ```ignore
//! let pvt = Pvt::init(dp.PVT, &dp.HP_SYS_CLKRST);
//! pvt.enable_monitor();
//! ```

use esp32p4_pac::{HP_SYS_CLKRST, PVT, hp_sys_clkrst, pvt};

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
        // `PVT_CLK_DIV` is 1, so the divider field is its `- 1`.
        clkrst.peri_clk_ctrl24.modify_bits(|v| {
            (v & !hp_sys_clkrst::PeriClkCtrl24::REG_PVT_CLK_DIV_NUM_MASK)
                | hp_sys_clkrst::PeriClkCtrl24::REG_PVT_CLK_EN
        });
        clkrst
            .peri_clk_ctrl25
            .modify_bits(|v| v | hp_sys_clkrst::PeriClkCtrl25::REG_PVT_PERI_GROUP4_CLK_EN);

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
}
