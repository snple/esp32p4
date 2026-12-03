//! LP I2C master.
//!
//! The LP I2C block is the HP controller's register file with the slave role
//! removed: no `MS_MODE`, no address-match interrupt bank. Transactions are
//! still the eight-word command list the HP driver uses — `RSTART`, `WRITE`,
//! `READ`, `STOP` — with the address in the transmit FIFO.
//!
//! Both lines are open drain and driven through the matrix, so SCL and SDA can
//! sit on any two LP pads; the pads keep their input path on so the controller
//! can read the bus back.

use crate::lp::clock;
use crate::lp::gpio::{self, InputSignal, OutputSignal, Pull};
use esp32p4_pac::{
    LP_I2C0, LP_PERI,
    lp_i2c0::{
        ClkConf, Comd0, Ctr, FifoConf, IntRaw, SclHighPeriod, SclLowPeriod, SclRstartSetup,
        SclStartHold, SclStopHold, SclStopSetup, SdaHold, SdaSample, To,
    },
    lp_peri::{ClkEn, ResetEn},
};

/// `RSTART` op code: send a START (or repeated START) condition.
const OPCODE_RSTART: u32 = 6;
/// `WRITE` op code: send `byte_num` bytes from the FIFO.
const OPCODE_WRITE: u32 = 1;
/// `STOP` op code: send a STOP and finish the command sequence.
const OPCODE_STOP: u32 = 2;
/// `READ` op code: receive `byte_num` bytes into the FIFO.
const OPCODE_READ: u32 = 3;
/// `END` op code: hold SCL low and stop fetching commands.
const OPCODE_END: u32 = 4;

fn i2c() -> &'static esp32p4_pac::lp_i2c0::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_I2C0::PTR }
}

/// Why a transaction did not finish cleanly.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// No device acknowledged the address or a data byte.
    Nack,
    /// SCL or the bus state machine stalled.
    TimeOut,
    /// Another master won the bus.
    ArbitrationLost,
}

fn command(bytes: u32, ack_en: bool, ack_value: bool, opcode: u32) -> u32 {
    (bytes & Comd0::COMMAND0_MASK)
        | (u32::from(ack_en) << 8)
        | (u32::from(ack_value) << 10)
        | (opcode << 11)
}

/// One LP I2C master.
pub struct LpI2c;

impl LpI2c {
    /// Enables the controller, routes SCL and SDA to the given pads and sets
    /// the bus clock.
    ///
    /// # Panics
    ///
    /// Panics when `scl_hz` cannot be produced from `LP_PERI_CLK`.
    pub fn init(scl_pin: u8, sda_pin: u8, scl_hz: u32) -> Self {
        clock::enable();
        // SAFETY: fixed MMIO blocks.
        let peri = unsafe { &*LP_PERI::PTR };
        peri.clk_en.modify_bits(|v| v | ClkEn::CK_EN_LP_I2C);
        peri.reset_en.modify_bits(|v| v | ResetEn::RST_EN_LP_I2C);
        peri.reset_en.modify_bits(|v| v & !ResetEn::RST_EN_LP_I2C);

        let i2c = i2c();
        i2c.ctr.write_bits(Ctr::CLK_EN);
        i2c.int_ena.write_bits(0);
        i2c.int_clr.write_bits(u32::MAX);

        gpio::route_input_pad(scl_pin, Pull::Up);
        gpio::route_input_pad(sda_pin, Pull::Up);
        gpio::connect_output(scl_pin, OutputSignal::I2cScl);
        gpio::connect_output(sda_pin, OutputSignal::I2cSda);
        gpio::connect_input(InputSignal::I2cScl, scl_pin);
        gpio::connect_input(InputSignal::I2cSda, sda_pin);

        let mut i2c_handle = Self;
        i2c_handle.set_frequency(scl_hz);
        i2c_handle
    }

    /// Programs the bus timing for `scl_hz`.
    pub fn set_frequency(&mut self, scl_hz: u32) {
        let source = clock::peri_hz();
        let clkm_div = (source / (scl_hz * 1024) + 1).max(1);
        let sclk = source / clkm_div;
        let half = (sclk / scl_hz / 2).max(8);
        let wait_high = if scl_hz >= 80_000 {
            (half / 2).saturating_sub(2)
        } else {
            half / 4
        };

        let i2c = i2c();
        i2c.clk_conf
            .write_bits((clkm_div - 1) & ClkConf::SCLK_DIV_NUM_MASK);
        i2c.scl_low_period
            .write_bits((half - 1) & SclLowPeriod::SCL_LOW_PERIOD_MASK);
        i2c.scl_high_period.write_bits(
            ((half - wait_high) & SclHighPeriod::SCL_HIGH_PERIOD_MASK)
                | ((wait_high << SclHighPeriod::SCL_WAIT_HIGH_PERIOD_OFFSET)
                    & SclHighPeriod::SCL_WAIT_HIGH_PERIOD_MASK),
        );
        i2c.sda_hold.write_bits((half / 4 - 1) & SdaHold::TIME_MASK);
        i2c.sda_sample
            .write_bits((half / 2 - 1) & SdaSample::TIME_MASK);
        i2c.scl_rstart_setup
            .write_bits((half - 1) & SclRstartSetup::TIME_MASK);
        i2c.scl_stop_setup
            .write_bits((half - 1) & SclStopSetup::TIME_MASK);
        i2c.scl_start_hold
            .write_bits((half - 1) & SclStartHold::TIME_MASK);
        i2c.scl_stop_hold
            .write_bits((half - 1) & SclStopHold::TIME_MASK);
        // Timeout with a value that covers a whole 10-bit transfer at any rate
        // the divider can produce.
        i2c.to
            .write_bits(To::TIME_OUT_EN | (0x1f & To::TIME_OUT_VALUE_MASK));

        // Open-drain outputs; the peripheral pulls low, the pull-ups raise.
        i2c.ctr
            .modify_bits(|v| (v | Ctr::CLK_EN) & !(Ctr::SDA_FORCE_OUT | Ctr::SCL_FORCE_OUT));
        i2c.fifo_conf
            .modify_bits(|v| v | FifoConf::TX_FIFO_RST | FifoConf::RX_FIFO_RST);
        i2c.fifo_conf
            .modify_bits(|v| v & !(FifoConf::TX_FIFO_RST | FifoConf::RX_FIFO_RST));
        i2c.ctr.modify_bits(|v| v | Ctr::CONF_UPGATE);
        let mut spins = 0;
        while i2c.ctr.read_bits() & Ctr::CONF_UPGATE != 0 {
            spins += 1;
            if spins > 10_000 {
                break;
            }
            core::hint::spin_loop();
        }
    }

    /// Whether a transfer ended cleanly.
    fn wait(&mut self) -> Result<(), Error> {
        let i2c = i2c();
        let mut spins = 0u32;
        loop {
            let raw = i2c.int_raw.read_bits();
            if raw & IntRaw::NACK_INT_RAW != 0 {
                i2c.int_clr.write_bits(u32::MAX);
                return Err(Error::Nack);
            }
            if raw & IntRaw::TIME_OUT_INT_RAW != 0 {
                i2c.int_clr.write_bits(u32::MAX);
                return Err(Error::TimeOut);
            }
            if raw & IntRaw::ARBITRATION_LOST_INT_RAW != 0 {
                i2c.int_clr.write_bits(u32::MAX);
                return Err(Error::ArbitrationLost);
            }
            if raw & IntRaw::TRANS_COMPLETE_INT_RAW != 0 {
                i2c.int_clr.write_bits(u32::MAX);
                return Ok(());
            }
            spins += 1;
            if spins > 4_000_000 {
                return Err(Error::TimeOut);
            }
        }
    }

    /// Prepares the FIFOs and interrupt flags for one command sequence.
    fn begin(&self) {
        let i2c = i2c();
        i2c.int_clr.write_bits(u32::MAX);
        i2c.fifo_conf
            .modify_bits(|v| v | FifoConf::TX_FIFO_RST | FifoConf::RX_FIFO_RST);
        i2c.fifo_conf
            .modify_bits(|v| v & !(FifoConf::TX_FIFO_RST | FifoConf::RX_FIFO_RST));
    }

    /// Writes `bytes` to the 7-bit `address`.
    pub fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Error> {
        assert!(bytes.len() + 1 <= 32, "the TX FIFO holds 32 bytes");
        self.begin();

        let i2c = i2c();
        i2c.data.write_bits(u32::from(address) << 1);
        for &byte in bytes {
            i2c.data.write_bits(u32::from(byte));
        }

        i2c.comd0
            .write_bits(command(0, false, false, OPCODE_RSTART));
        // The address and the payload are one WRITE command; `ack_check_en`
        // makes the controller stop and report when the slave NACKs.
        i2c.comd1
            .write_bits(command(1 + bytes.len() as u32, true, false, OPCODE_WRITE));
        i2c.comd2.write_bits(command(0, false, false, OPCODE_STOP));
        // Without END the state machine keeps fetching the stale slots after
        // STOP and stalls the bus (same trap as the HP controller).
        i2c.comd3.write_bits(command(0, false, false, OPCODE_END));
        i2c.ctr.modify_bits(|v| v | Ctr::TRANS_START);
        self.wait()
    }

    /// Reads into `buf` from the 7-bit `address`.
    pub fn read(&mut self, address: u8, buf: &mut [u8]) -> Result<(), Error> {
        if buf.is_empty() {
            return Ok(());
        }
        assert!(buf.len() <= 32, "the RX FIFO holds 32 bytes");
        self.begin();

        let i2c = i2c();
        i2c.data.write_bits(u32::from(address) << 1 | 1);

        i2c.comd0
            .write_bits(command(0, false, false, OPCODE_RSTART));
        i2c.comd1.write_bits(command(1, true, false, OPCODE_WRITE));
        // Every byte but the last is acknowledged; the last one is NACKed so
        // the slave releases SDA.
        let mut slot = 2;
        if buf.len() > 1 {
            Self::write_command(
                slot,
                command(buf.len() as u32 - 1, false, false, OPCODE_READ),
            );
            slot += 1;
        }
        Self::write_command(slot, command(1, false, true, OPCODE_READ));
        slot += 1;
        Self::write_command(slot, command(0, false, false, OPCODE_STOP));
        slot += 1;
        Self::write_command(slot, command(0, false, false, OPCODE_END));

        i2c.ctr.modify_bits(|v| v | Ctr::TRANS_START);
        self.wait()?;

        for slot in buf.iter_mut() {
            *slot = i2c.data.read_bits() as u8;
        }
        Ok(())
    }

    /// Writes one command word; the eight registers are separate PAC types.
    fn write_command(index: usize, value: u32) {
        let i2c = i2c();
        match index {
            0 => i2c.comd0.write_bits(value),
            1 => i2c.comd1.write_bits(value),
            2 => i2c.comd2.write_bits(value),
            3 => i2c.comd3.write_bits(value),
            4 => i2c.comd4.write_bits(value),
            5 => i2c.comd5.write_bits(value),
            6 => i2c.comd6.write_bits(value),
            _ => i2c.comd7.write_bits(value),
        }
    }

    /// Whether a device answers at the 7-bit `address`.
    pub fn probe(&mut self, address: u8) -> bool {
        self.write(address, &[]).is_ok()
    }

    /// Whether `CTR.CONF_UPGATE` is still set: the timing registers only take
    /// effect once it clears.
    pub fn conf_upgate(&self) -> bool {
        i2c().ctr.read_bits() & Ctr::CONF_UPGATE != 0
    }

    /// The raw interrupt flags, for diagnostics.
    pub fn raw_interrupts(&self) -> u32 {
        i2c().int_raw.read_bits()
    }

    /// Clears every interrupt flag.
    pub fn clear_interrupt(&self) {
        i2c().int_clr.write_bits(u32::MAX);
    }
}
