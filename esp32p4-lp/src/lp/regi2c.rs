//! Analogue I2C master ("regi2c") from the LP core.
//!
//! The SAR ADC's trim registers are not memory mapped: they live in an analog
//! register file behind the `LP_I2C_ANA_MST` block, which speaks a tiny
//! command protocol:
//!
//! ```text
//! bit  25    BUSY   (read only)
//! bit  24    WRITE  1 = write, 0 = read
//! bits 23:16 DATA
//! bits 15:8  register address inside the analog block
//! bits 7:0   analog block id (the I2C slave address)
//! ```
//!
//! Writing a command starts the transfer; the master clears `BUSY` when the
//! analog block has acknowledged it.
//!
//! Only the SAR ADC / temperature sensor block is reachable here, which is
//! all an LP image needs: the per-attenuation initial code has to be handed to
//! the SAR before a conversion, otherwise the result carries a large offset.
//! The HAL's [`regi2c`](../esp32p4-hal/src/regi2c.rs) covers every block, but
//! it needs the HP-side clock tree; this one only opens the parts the LP core
//! can reach.
//!
//! # Clocking
//!
//! The master runs from the 160 MHz reference, which lives in the HP clock
//! block. This module selects that source but leaves the enable alone: the HP
//! side opens it at boot, and the reference only exists while the HP domain is
//! powered. A standalone LP image that runs with the HP domain off would need
//! the enable set before the HP goes down.
//!
//! # Concurrency
//!
//! The master has a single bus and no arbitration, and [`enable`] pulses its
//! reset. Nothing else may use `LP_I2C_ANA_MST` while an LP image does — in
//! particular the HP crates' `regi2c` must not run concurrently.

use esp32p4_pac::{
    LP_I2C_ANA_MST, LP_PERI,
    lp_peri::{ClkEn, ResetEn},
};

/// Analog block id of the SAR ADC / temperature sensor.
pub const SAR_ADC: u8 = 0x69;

/// `ANA_CONF2` bit that selects the SAR ADC / temperature sensor block.
const SELECT_SAR_ADC: u32 = 1 << 7;

/// `I2C0_CTRL` bit that starts a write transfer.
const WRITE_EN: u32 = 1 << 24;
/// `I2C0_CTRL` bit that reports a transfer in progress.
const BUSY: u32 = 1 << 25;
const DATA_SHIFT: u32 = 16;
const ADDR_SHIFT: u32 = 8;

/// Polling budget for one transfer, in loop iterations.
const TIMEOUT_ITERATIONS: u32 = 100_000;

fn mst() -> &'static esp32p4_pac::lp_i2c_ana_mst::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_I2C_ANA_MST::PTR }
}

/// Opens the bus clock gate, pulses the reset and selects the 160 MHz
/// reference as the master's clock.
///
/// The reference enable itself belongs to the HP clock block and is left as
/// the HP side configured it.
pub fn enable() {
    // SAFETY: fixed MMIO blocks.
    let peri = unsafe { &*LP_PERI::PTR };
    // The 160 MHz reference lives in the HP clock block; an LP image can
    // request it, but on this chip the HP side has already opened it.
    peri.clk_en.modify_bits(|v| v | ClkEn::CK_EN_LP_I2CMST);
    peri.reset_en.modify_bits(|v| v | ResetEn::RST_EN_LP_I2CMST);
    peri.reset_en
        .modify_bits(|v| v & !ResetEn::RST_EN_LP_I2CMST);
    mst().clk160m.set_clk_i2c_mst_sel_160m();
}

/// Powers the analogue I2C bus the SAR ADC and the temperature sensor share.
///
/// The sequence is the one the HP `regi2c` module uses: reset the bus, power
/// it, then release the reset. Safe to repeat.
pub fn power_sar_analogue() {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    let pmu = unsafe { &*esp32p4_pac::PMU::PTR };
    pmu.rf_pwc.clr_perif_i2c_rstb();
    for _ in 0..200 {
        core::hint::spin_loop();
    }
    pmu.rf_pwc.set_xpd_perif_i2c();
    for _ in 0..200 {
        core::hint::spin_loop();
    }
    pmu.rf_pwc.set_perif_i2c_rstb();
}

/// Writes `value` to register `addr` of the SAR ADC analog block.
///
/// # Panics
///
/// Panics if the master never reports idle, which means the analog bus is not
/// powered (see [`crate::lp::adc`]) or the block is not clocked.
pub fn write_sar_adc(addr: u8, value: u8) {
    let mst = mst();

    // One master at a time: drop every block select, then point at the SAR.
    mst.ana_conf1.modify_bits(|_| 0);
    mst.ana_conf2.modify_bits(|_| SELECT_SAR_ADC);

    wait_idle();
    let command = u32::from(SAR_ADC)
        | (u32::from(addr) << ADDR_SHIFT)
        | (u32::from(value) << DATA_SHIFT)
        | WRITE_EN;
    mst.i2c0_ctrl.write_i2c0_ctrl(command);
    wait_idle();
}

/// Reads register `addr` of the SAR ADC analog block.
///
/// # Panics
///
/// Panics if the master never reports idle.
pub fn read_sar_adc(addr: u8) -> u8 {
    let mst = mst();

    mst.ana_conf1.modify_bits(|_| 0);
    mst.ana_conf2.modify_bits(|_| SELECT_SAR_ADC);

    wait_idle();
    let command = u32::from(SAR_ADC) | (u32::from(addr) << ADDR_SHIFT);
    mst.i2c0_ctrl.write_i2c0_ctrl(command);
    wait_idle();

    ((mst.i2c0_ctrl.read_bits() >> DATA_SHIFT) & 0xff) as u8
}

/// Waits until `I2C0_CTRL.BUSY` clears.
fn wait_idle() {
    let mut spins = 0u32;
    while mst().i2c0_ctrl.read_bits() & BUSY != 0 {
        spins += 1;
        assert!(spins < TIMEOUT_ITERATIONS, "analogue I2C bus is stuck");
        core::hint::spin_loop();
    }
}
