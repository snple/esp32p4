//! ES8311 mono codec driver: I2C register layer and bring-up.
//!
//! The register values follow the sequence of Espressif's `esp_codec_dev`
//! driver (`es8311.c`): the codec runs as an I2S slave with MCLK = 256 × fs,
//! which is what the board wires to the SoC's MCLK output.
//!
//! Only the parts a USB sound card needs are exposed: power-up, format and
//! sample-rate setup, DAC mute and volume, and a raw register escape hatch.

use esp32p4_hal::i2c::{Error as I2cError, I2c0};

/// 7-bit I2C address of the codec (the `CE` pin strapped low).
pub const DEFAULT_ADDRESS: u8 = 0x18;

// Register map.
const REG_RESET: u8 = 0x00;
const REG_CLK_MGR_01: u8 = 0x01;
const REG_CLK_MGR_02: u8 = 0x02;
const REG_CLK_MGR_03: u8 = 0x03;
const REG_CLK_MGR_04: u8 = 0x04;
const REG_CLK_MGR_05: u8 = 0x05;
const REG_CLK_MGR_06: u8 = 0x06;
const REG_CLK_MGR_07: u8 = 0x07;
const REG_CLK_MGR_08: u8 = 0x08;
const REG_SDP_IN: u8 = 0x09;
const REG_SDP_OUT: u8 = 0x0A;
const REG_SYS_0B: u8 = 0x0B;
const REG_SYS_0C: u8 = 0x0C;
const REG_SYS_0D: u8 = 0x0D;
const REG_SYS_0E: u8 = 0x0E;
const REG_SYS_10: u8 = 0x10;
const REG_SYS_11: u8 = 0x11;
const REG_SYS_12: u8 = 0x12;
const REG_SYS_13: u8 = 0x13;
const REG_SYS_14: u8 = 0x14;
const REG_ADC_15: u8 = 0x15;
const REG_ADC_16: u8 = 0x16;
const REG_ADC_17: u8 = 0x17;
const REG_ADC_1B: u8 = 0x1B;
const REG_ADC_1C: u8 = 0x1C;
const REG_DAC_31: u8 = 0x31;
const REG_DAC_32: u8 = 0x32;
const REG_DAC_37: u8 = 0x37;
const REG_GPIO_44: u8 = 0x44;
const REG_GP_45: u8 = 0x45;

/// Which halves of the codec to power up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)] // the board uses `Both`; `Dac`/`Adc` are part of the driver API
pub enum Mode {
    /// DAC only.
    Dac,
    /// ADC only.
    Adc,
    /// Both the DAC and the ADC.
    Both,
}

/// Sampling rates the 256 × fs clock table covers.
///
/// Every entry uses pre-divider 1, multiplier 1, ADC/DAC divider 1, single
/// speed, LRCK divider 0xff and BCLK divider 4; only the DAC oversampling ratio
/// differs at 8 kHz.
fn dac_osr(rate: u32) -> Option<u8> {
    match rate {
        8_000 => Some(0x20),
        11_025 | 12_000 | 16_000 | 22_050 | 24_000 | 32_000 | 44_100 | 48_000 => Some(0x10),
        _ => None,
    }
}

/// Volume range the DAC register covers: 0x00 = −95.5 dB, 0xFF = +32 dB.
const VOLUME_MIN_DB_X256: i32 = -95 * 256 - 128; // −95.5 dB
const VOLUME_MAX_DB_X256: i32 = 32 * 256;
const VOLUME_REG_MIN: u8 = 0x00;
const VOLUME_REG_MAX: u8 = 0xFF;

/// An ES8311 on an I2C bus.
pub struct Es8311<'a> {
    i2c: &'a I2c0,
    address: u8,
}

impl<'a> Es8311<'a> {
    /// Wrap the codec at `address` (usually [`DEFAULT_ADDRESS`]).
    pub const fn new(i2c: &'a I2c0, address: u8) -> Self {
        Self { i2c, address }
    }

    /// Whether anything acknowledges the codec's address.
    pub fn probe(&self) -> Result<(), I2cError> {
        self.i2c.probe(self.address)
    }

    /// Power the codec up and set it to `rate` and `bits` per sample.
    ///
    /// `rate` must be one of the rates in the 256 × fs table; the I2S clock
    /// has to be MCLK = 256 × `rate` on the codec's MCLK pin.
    pub fn init(&mut self, rate: u32, bits: u8, mode: Mode) -> Result<(), I2cError> {
        self.open(mode)?;
        self.start(mode)?;
        self.set_format(bits)?;
        self.set_sample_rate(rate)
    }

    /// Set the DAC volume from a value in 1/256 dB.
    ///
    /// The mapping is the linear one between the register's −95.5 dB and
    /// +32 dB ends, which is the range the UAC 2.0 Feature Unit reports.
    pub fn set_volume_x256(&mut self, db_x256: i16) -> Result<(), I2cError> {
        let db = i32::from(db_x256).clamp(VOLUME_MIN_DB_X256, VOLUME_MAX_DB_X256);
        let span = VOLUME_MAX_DB_X256 - VOLUME_MIN_DB_X256;
        let steps = i32::from(VOLUME_REG_MAX - VOLUME_REG_MIN);
        let reg = (db - VOLUME_MIN_DB_X256) * steps / span;
        let reg = reg.clamp(i32::from(VOLUME_REG_MIN), i32::from(VOLUME_REG_MAX)) as u8;
        self.write(REG_DAC_32, reg)
    }

    /// Mute or unmute the DAC.
    pub fn set_mute(&mut self, mute: bool) -> Result<(), I2cError> {
        let value = self.read(REG_DAC_31)? & 0x9f;
        let value = if mute { value | 0x60 } else { value };
        self.write(REG_DAC_31, value)
    }

    /// Set the microphone gain, in the codec's 6 dB steps (0 to 42 dB).
    #[allow(dead_code)] // the default 0 dB gain from `init` is enough here
    pub fn set_mic_gain_db(&mut self, db: u8) -> Result<(), I2cError> {
        let step = (db.min(42) / 6) + 1;
        self.write(REG_ADC_16, step)
    }

    /// Read a register.
    pub fn read(&self, reg: u8) -> Result<u8, I2cError> {
        let mut value = [0u8; 1];
        self.i2c.write_read(self.address, &[reg], &mut value)?;
        Ok(value[0])
    }

    /// Write a register.
    pub fn write(&mut self, reg: u8, value: u8) -> Result<(), I2cError> {
        self.i2c.write(self.address, &[reg, value])
    }

    // ── Bring-up steps ──────────────────────────────────────────────────────

    /// `es8311_open`: reset the clock manager, enable the reference and leave
    /// the codec in slave mode with the internal MCLK path.
    fn open(&mut self, mode: Mode) -> Result<(), I2cError> {
        if self.read(REG_SYS_0D)? != 0xFA {
            self.write(REG_SYS_0D, 0xFA)?;
        }
        // I2C noise immunity; the first write after power-up is sometimes
        // dropped, so write it twice like the reference driver does.
        self.write(REG_GPIO_44, 0x08)?;
        self.write(REG_GPIO_44, 0x08)?;

        self.write(REG_CLK_MGR_01, 0x30)?;
        self.write(REG_CLK_MGR_02, 0x00)?;
        self.write(REG_CLK_MGR_03, 0x10)?;
        self.write(REG_ADC_16, 0x24)?;
        self.write(REG_CLK_MGR_04, 0x10)?;
        self.write(REG_CLK_MGR_05, 0x00)?;
        self.write(REG_SYS_0B, 0x00)?;
        self.write(REG_SYS_0C, 0x00)?;
        self.write(REG_SYS_10, 0x1F)?;
        self.write(REG_SYS_11, 0x7F)?;
        self.write(REG_RESET, 0x80)?;

        // Slave mode: the SoC drives SCLK and LRCK.
        let value = self.read(REG_RESET)? & !0x40;
        self.write(REG_RESET, value)?;

        // MCLK from the pin, not inverted.
        self.write(REG_CLK_MGR_01, 0x3F)?;

        // SCLK not inverted.
        let value = self.read(REG_CLK_MGR_06)? & !0x20;
        self.write(REG_CLK_MGR_06, value)?;

        self.write(REG_SYS_13, 0x10)?;
        self.write(REG_ADC_1B, 0x0A)?;
        self.write(REG_ADC_1C, 0x6A)?;

        if mode == Mode::Adc {
            self.write(REG_GPIO_44, 0x08)?;
        } else {
            // Internal reference from ADCL + DACR.
            self.write(REG_GPIO_44, 0x58)?;
        }
        Ok(())
    }

    /// `es8311_start`: un-mute the data paths and enable the analog blocks.
    fn start(&mut self, mode: Mode) -> Result<(), I2cError> {
        self.write(REG_RESET, 0x80)?;
        self.write(REG_CLK_MGR_01, 0x3F)?;

        let mut dac_iface = self.read(REG_SDP_IN)? & !0x40;
        let mut adc_iface = self.read(REG_SDP_OUT)? & !0x40;
        if matches!(mode, Mode::Adc | Mode::Both) {
            adc_iface &= !0x40;
        }
        if matches!(mode, Mode::Dac | Mode::Both) {
            dac_iface &= !0x40;
        }
        self.write(REG_SDP_IN, dac_iface)?;
        self.write(REG_SDP_OUT, adc_iface)?;

        self.write(REG_ADC_17, 0xBF)?;
        self.write(REG_SYS_0E, 0x02)?;
        if matches!(mode, Mode::Dac | Mode::Both) {
            self.write(REG_SYS_12, 0x00)?;
        }
        self.write(REG_SYS_14, 0x1A)?;

        // Analog microphone, not the digital one.
        let value = self.read(REG_SYS_14)? & !0x40;
        self.write(REG_SYS_14, value)?;

        self.write(REG_SYS_0D, 0x01)?;
        self.write(REG_ADC_15, 0x40)?;
        self.write(REG_DAC_37, 0x08)?;
        self.write(REG_GP_45, 0x00)
    }

    /// Set the I2S data format to Philips, `bits` per sample.
    fn set_format(&mut self, bits: u8) -> Result<(), I2cError> {
        let mut dac_iface = self.read(REG_SDP_IN)?;
        let mut adc_iface = self.read(REG_SDP_OUT)?;

        // Format bits [1:0] = 0: standard I2S.
        dac_iface &= !0x03;
        adc_iface &= !0x03;

        match bits {
            24 => {
                dac_iface &= !0x1C;
                adc_iface &= !0x1C;
            }
            32 => {
                dac_iface |= 0x10;
                adc_iface |= 0x10;
            }
            _ => {
                dac_iface |= 0x0C;
                adc_iface |= 0x0C;
            }
        }

        self.write(REG_SDP_IN, dac_iface)?;
        self.write(REG_SDP_OUT, adc_iface)
    }

    /// `es8311_config_sample`: the dividers for MCLK = 256 × `rate`.
    fn set_sample_rate(&mut self, rate: u32) -> Result<(), I2cError> {
        let dac_osr = dac_osr(rate).ok_or(I2cError::Timeout)?;

        // Pre-divider 1, multiplier 1.
        let value = self.read(REG_CLK_MGR_02)? & 0x07;
        self.write(REG_CLK_MGR_02, value)?;

        // ADC and DAC dividers 1.
        self.write(REG_CLK_MGR_05, 0x00)?;

        // Single speed, ADC oversampling 0x10.
        let value = (self.read(REG_CLK_MGR_03)? & 0x80) | 0x10;
        self.write(REG_CLK_MGR_03, value)?;

        // DAC oversampling.
        let value = (self.read(REG_CLK_MGR_04)? & 0x80) | dac_osr;
        self.write(REG_CLK_MGR_04, value)?;

        // LRCK divider 0xff.
        let value = self.read(REG_CLK_MGR_07)? & 0xC0;
        self.write(REG_CLK_MGR_07, value)?;
        self.write(REG_CLK_MGR_08, 0xFF)?;

        // BCLK divider 4 (only used in master mode, but kept identical to the
        // reference sequence).
        let value = (self.read(REG_CLK_MGR_06)? & 0xE0) | 0x03;
        self.write(REG_CLK_MGR_06, value)
    }
}
