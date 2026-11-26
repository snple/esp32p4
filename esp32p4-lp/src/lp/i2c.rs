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
use crate::regs::{
    LP_CK_EN_LP_I2C, LP_I2C_CTR_CLK_EN, LP_I2C_CTR_CONF_UPGATE, LP_I2C_INT_ALL,
    LP_I2C_INT_ARBITRATION_LOST, LP_I2C_INT_NACK, LP_I2C_INT_TIME_OUT, LP_I2C_INT_TRANS_COMPLETE,
    LP_RST_EN_LP_I2C, lp_i2c, lp_peri,
};

/// `RESTART` op code: send the address byte from the FIFO and (re)start.
const OPCODE_RSTART: u32 = 6;
/// `WRITE` op code: send `byte_num` bytes from the FIFO.
const OPCODE_WRITE: u32 = 1;
/// `READ` op code: receive `byte_num` bytes into the FIFO.
const OPCODE_READ: u32 = 2;
/// `STOP` op code.
const OPCODE_STOP: u32 = 3;

/// `LP_I2C_CTR.TRANS_START`.
const CTR_TRANS_START: u32 = 1 << 5;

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
    (bytes & 0xff) | (u32::from(ack_en) << 8) | (u32::from(ack_value) << 10) | (opcode << 11)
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
    pub fn new(scl_pin: u8, sda_pin: u8, scl_hz: u32) -> Self {
        clock::enable();
        let peri = lp_peri();
        peri.clk_en.set(LP_CK_EN_LP_I2C);
        peri.reset_en.set(LP_RST_EN_LP_I2C);
        peri.reset_en.clear(LP_RST_EN_LP_I2C);

        let i2c = lp_i2c();
        i2c.ctr.write(LP_I2C_CTR_CLK_EN);
        i2c.int_ena.write(0);
        i2c.int_clr.write(LP_I2C_INT_ALL);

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

        let i2c = lp_i2c();
        i2c.clk_conf.write(clkm_div - 1);
        i2c.scl_low_period.write(half - 1);
        i2c.scl_high_period
            .write(((half - wait_high) << 0) | (wait_high << 9));
        i2c.sda_hold.write(half / 4 - 1);
        i2c.sda_sample.write(half / 2 - 1);
        i2c.scl_rstart_setup.write(half - 1);
        i2c.scl_stop_setup.write(half - 1);
        i2c.scl_start_hold.write(half - 1);
        i2c.scl_stop_hold.write(half - 1);
        // Timeout with a value that covers a whole 10-bit transfer at any rate
        // the divider can produce.
        i2c.to.write((1 << 5) | 0x1f);

        // Open-drain outputs; the peripheral pulls low, the pull-ups raise.
        i2c.ctr.modify(|v| (v | LP_I2C_CTR_CLK_EN) & !0b11);
        i2c.fifo_conf.set(1 << 13 | 1 << 12);
        i2c.fifo_conf.clear(1 << 13 | 1 << 12);
        i2c.ctr.set(LP_I2C_CTR_CONF_UPGATE);
        let mut spins = 0;
        while i2c.ctr.read() & LP_I2C_CTR_CONF_UPGATE != 0 {
            spins += 1;
            if spins > 10_000 {
                break;
            }
            core::hint::spin_loop();
        }
    }

    /// Whether a transfer ended cleanly.
    fn wait(&mut self) -> Result<(), Error> {
        let i2c = lp_i2c();
        let mut spins = 0u32;
        loop {
            let raw = i2c.int_raw.read();
            if raw & LP_I2C_INT_NACK != 0 {
                i2c.int_clr.write(LP_I2C_INT_ALL);
                return Err(Error::Nack);
            }
            if raw & LP_I2C_INT_TIME_OUT != 0 {
                i2c.int_clr.write(LP_I2C_INT_ALL);
                return Err(Error::TimeOut);
            }
            if raw & LP_I2C_INT_ARBITRATION_LOST != 0 {
                i2c.int_clr.write(LP_I2C_INT_ALL);
                return Err(Error::ArbitrationLost);
            }
            if raw & LP_I2C_INT_TRANS_COMPLETE != 0 {
                i2c.int_clr.write(LP_I2C_INT_ALL);
                return Ok(());
            }
            spins += 1;
            if spins > 4_000_000 {
                return Err(Error::TimeOut);
            }
        }
    }

    /// Writes `bytes` to the 7-bit `address`.
    pub fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Error> {
        let i2c = lp_i2c();
        i2c.int_clr.write(LP_I2C_INT_ALL);
        i2c.fifo_conf.set(1 << 13 | 1 << 12);
        i2c.fifo_conf.clear(1 << 13 | 1 << 12);

        i2c.data.write(u32::from(address) << 1);
        for &byte in bytes {
            i2c.data.write(u32::from(byte));
        }

        i2c.comd[0].write(command(1, true, false, OPCODE_RSTART));
        if bytes.is_empty() {
            i2c.comd[1].write(command(0, false, false, OPCODE_STOP));
        } else {
            i2c.comd[1].write(command(bytes.len() as u32, false, false, OPCODE_WRITE));
            i2c.comd[2].write(command(0, false, false, OPCODE_STOP));
        }
        i2c.ctr.set(CTR_TRANS_START);
        self.wait()
    }

    /// Reads into `buf` from the 7-bit `address`.
    pub fn read(&mut self, address: u8, buf: &mut [u8]) -> Result<(), Error> {
        let i2c = lp_i2c();
        i2c.int_clr.write(LP_I2C_INT_ALL);
        i2c.fifo_conf.set(1 << 13 | 1 << 12);
        i2c.fifo_conf.clear(1 << 13 | 1 << 12);

        i2c.data.write(u32::from(address) << 1 | 1);
        i2c.comd[0].write(command(1, true, false, OPCODE_RSTART));
        // The last byte gets a NACK so the slave releases SDA.
        i2c.comd[1].write(command(buf.len() as u32, true, true, OPCODE_READ));
        i2c.comd[2].write(command(0, false, false, OPCODE_STOP));
        i2c.ctr.set(CTR_TRANS_START);
        self.wait()?;

        for slot in buf.iter_mut() {
            *slot = i2c.data.read() as u8;
        }
        Ok(())
    }

    /// Whether a device answers at the 7-bit `address`.
    pub fn probe(&mut self, address: u8) -> bool {
        self.write(address, &[]).is_ok()
    }

    /// The raw interrupt flags, for diagnostics.
    pub fn raw_interrupts(&self) -> u32 {
        lp_i2c().int_raw.read()
    }

    /// Clears every interrupt flag.
    pub fn clear_interrupt(&self) {
        lp_i2c().int_clr.write(LP_I2C_INT_ALL);
    }
}
