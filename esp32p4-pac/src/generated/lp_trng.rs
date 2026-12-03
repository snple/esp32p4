//! LP_TRNG
//! Low-power True Random Number Generator

#![allow(dead_code)]

pub const BASE: u32 = 0x50126000;

/// RNG_CFG Register
///
/// configure rng register
///
/// Address offset: 0x0000
/// Reset value: 0x000003ff
///
/// ## Fields
///
/// - **RNG_SAMPLE_ENABLE** `[0]` (RW)
///
///   enable rng RO: 1 enables the ring-oscillator noise source
///
/// - **RNG_TIMER_PSCALE** `[8:1]` (RW)
///
///   configure rng timer clk div
///
/// - **RNG_TIMER_EN** `[9]` (RW)
///
///   enable rng xor async rng timer
///
/// - **RNG_SAMPLE_CNT** `[31:24]` (RO)
///
///   get rng RO sample cnt
#[repr(transparent)]
pub struct RngCfg {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for RngCfg {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl RngCfg {
    // ======== Field Constants ========

    /// **RNG_SAMPLE_ENABLE**
    ///
    /// enable rng RO: 1 enables the ring-oscillator noise source
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const RNG_SAMPLE_ENABLE_OFFSET: u32 = 0;
    pub const RNG_SAMPLE_ENABLE_MASK: u32 = 0x00000001;
    pub const RNG_SAMPLE_ENABLE: u32 = 1 << 0;

    /// **RNG_TIMER_PSCALE**
    ///
    /// configure rng timer clk div
    ///
    /// Bits `[8:1]`, mask `0x000001fe`
    pub const RNG_TIMER_PSCALE_OFFSET: u32 = 1;
    pub const RNG_TIMER_PSCALE_MASK: u32 = 0x000001fe;

    /// **RNG_TIMER_EN**
    ///
    /// enable rng xor async rng timer
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const RNG_TIMER_EN_OFFSET: u32 = 9;
    pub const RNG_TIMER_EN_MASK: u32 = 0x00000200;
    pub const RNG_TIMER_EN: u32 = 1 << 9;

    /// **RNG_SAMPLE_CNT**
    ///
    /// get rng RO sample cnt
    ///
    /// Bits `[31:24]`, mask `0xff000000`
    pub const RNG_SAMPLE_CNT_OFFSET: u32 = 24;
    pub const RNG_SAMPLE_CNT_MASK: u32 = 0xff000000;

    // ======== Field Accessors ========

    /// **RNG_SAMPLE_ENABLE** `[0]` (RW)
    ///
    /// enable rng RO: 1 enables the ring-oscillator noise source
    #[inline(always)]
    pub fn rng_sample_enable(&self) -> bool {
        (self.value.read_bits() & Self::RNG_SAMPLE_ENABLE_MASK) != 0
    }

    /// Set RNG_SAMPLE_ENABLE bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_rng_sample_enable(&self) {
        self.value.modify_bits(|r| r | Self::RNG_SAMPLE_ENABLE_MASK);
    }

    /// Clear RNG_SAMPLE_ENABLE bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_rng_sample_enable(&self) {
        self.value
            .modify_bits(|r| r & !Self::RNG_SAMPLE_ENABLE_MASK);
    }

    /// **RNG_TIMER_PSCALE** `[8:1]` (RW)
    ///
    /// configure rng timer clk div
    #[inline(always)]
    pub fn rng_timer_pscale(&self) -> u32 {
        (self.value.read_bits() & Self::RNG_TIMER_PSCALE_MASK) >> Self::RNG_TIMER_PSCALE_OFFSET
    }

    /// Write **RNG_TIMER_PSCALE** `[8:1]` (RW)
    ///
    /// configure rng timer clk div
    #[inline(always)]
    pub fn write_rng_timer_pscale(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::RNG_TIMER_PSCALE_MASK)
                | ((value << Self::RNG_TIMER_PSCALE_OFFSET) & Self::RNG_TIMER_PSCALE_MASK)
        });
    }

    /// **RNG_TIMER_EN** `[9]` (RW)
    ///
    /// enable rng xor async rng timer
    #[inline(always)]
    pub fn rng_timer_en(&self) -> bool {
        (self.value.read_bits() & Self::RNG_TIMER_EN_MASK) != 0
    }

    /// Set RNG_TIMER_EN bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_rng_timer_en(&self) {
        self.value.modify_bits(|r| r | Self::RNG_TIMER_EN_MASK);
    }

    /// Clear RNG_TIMER_EN bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_rng_timer_en(&self) {
        self.value.modify_bits(|r| r & !Self::RNG_TIMER_EN_MASK);
    }

    /// **RNG_SAMPLE_CNT** `[31:24]` (RO)
    ///
    /// get rng RO sample cnt
    #[inline(always)]
    pub fn rng_sample_cnt(&self) -> u32 {
        (self.value.read_bits() & Self::RNG_SAMPLE_CNT_MASK) >> Self::RNG_SAMPLE_CNT_OFFSET
    }
}

/// RNG_CFG value type for batch read/modify/write operations
///
/// Use `rngcfg.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `rngcfg.write_val(val)`.
#[derive(Clone, Copy)]
pub struct RngCfgVal {
    bits: u32,
}

impl RngCfgVal {
    /// Create from raw bits
    #[inline(always)]
    pub const fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    /// Get the raw bits
    #[inline(always)]
    pub const fn bits(&self) -> u32 {
        self.bits
    }

    /// Create with reset value
    #[inline(always)]
    pub const fn reset_val() -> Self {
        Self { bits: 0x000003ff }
    }

    /// Read **RNG_SAMPLE_ENABLE** `[0:0]`
    ///
    /// enable rng RO: 1 enables the ring-oscillator noise source
    #[inline(always)]
    pub const fn rng_sample_enable(&self) -> bool {
        (self.bits & RngCfg::RNG_SAMPLE_ENABLE_MASK) != 0
    }

    /// Read **RNG_TIMER_PSCALE** `[8:1]`
    ///
    /// configure rng timer clk div
    #[inline(always)]
    pub const fn rng_timer_pscale(&self) -> u32 {
        (self.bits & RngCfg::RNG_TIMER_PSCALE_MASK) >> RngCfg::RNG_TIMER_PSCALE_OFFSET
    }

    /// Read **RNG_TIMER_EN** `[9:9]`
    ///
    /// enable rng xor async rng timer
    #[inline(always)]
    pub const fn rng_timer_en(&self) -> bool {
        (self.bits & RngCfg::RNG_TIMER_EN_MASK) != 0
    }

    /// Read **RNG_SAMPLE_CNT** `[31:24]`
    ///
    /// get rng RO sample cnt
    #[inline(always)]
    pub const fn rng_sample_cnt(&self) -> u32 {
        (self.bits & RngCfg::RNG_SAMPLE_CNT_MASK) >> RngCfg::RNG_SAMPLE_CNT_OFFSET
    }

    /// Set **RNG_SAMPLE_ENABLE** `[0:0]`
    ///
    /// enable rng RO: 1 enables the ring-oscillator noise source
    #[inline(always)]
    pub const fn with_rng_sample_enable(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | RngCfg::RNG_SAMPLE_ENABLE_MASK
            } else {
                self.bits & !RngCfg::RNG_SAMPLE_ENABLE_MASK
            },
        }
    }

    /// Set **RNG_TIMER_PSCALE** `[8:1]`
    ///
    /// configure rng timer clk div
    #[inline(always)]
    pub const fn with_rng_timer_pscale(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !RngCfg::RNG_TIMER_PSCALE_MASK)
                | ((value << RngCfg::RNG_TIMER_PSCALE_OFFSET) & RngCfg::RNG_TIMER_PSCALE_MASK),
        }
    }

    /// Set **RNG_TIMER_EN** `[9:9]`
    ///
    /// enable rng xor async rng timer
    #[inline(always)]
    pub const fn with_rng_timer_en(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | RngCfg::RNG_TIMER_EN_MASK
            } else {
                self.bits & !RngCfg::RNG_TIMER_EN_MASK
            },
        }
    }
}

impl Default for RngCfgVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl RngCfg {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> RngCfgVal {
        RngCfgVal::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: RngCfgVal) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(RngCfgVal) -> RngCfgVal>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// RNG_DATA Register
///
/// rng result register
///
/// Address offset: 0x0004
///
/// ## Fields
///
/// - **RNG_DATA** `[31:0]` (RO)
///
///   get rng data
#[repr(transparent)]
pub struct RngData {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for RngData {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl RngData {
    // ======== Field Constants ========

    /// **RNG_DATA**
    ///
    /// get rng data
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const RNG_DATA_OFFSET: u32 = 0;
    pub const RNG_DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **RNG_DATA** `[31:0]` (RO)
    ///
    /// get rng data
    #[inline(always)]
    pub fn rng_data(&self) -> u32 {
        (self.value.read_bits() & Self::RNG_DATA_MASK) >> Self::RNG_DATA_OFFSET
    }
}

/// RNG_DATA value type for batch read/modify/write operations
///
/// Use `rngdata.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `rngdata.write_val(val)`.
#[derive(Clone, Copy)]
pub struct RngDataVal {
    bits: u32,
}

impl RngDataVal {
    /// Create from raw bits
    #[inline(always)]
    pub const fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    /// Get the raw bits
    #[inline(always)]
    pub const fn bits(&self) -> u32 {
        self.bits
    }

    /// Read **RNG_DATA** `[31:0]`
    ///
    /// get rng data
    #[inline(always)]
    pub const fn rng_data(&self) -> u32 {
        (self.bits & RngData::RNG_DATA_MASK) >> RngData::RNG_DATA_OFFSET
    }
}

impl Default for RngDataVal {
    fn default() -> Self {
        Self { bits: 0 }
    }
}

impl RngData {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> RngDataVal {
        RngDataVal::from_bits(self.value.read_bits())
    }
}

/// RNG_RSTN Register
///
/// rng rstn register
///
/// Address offset: 0x0008
/// Reset value: 0x00000001
///
/// ## Fields
///
/// - **RNG_RSTN** `[0]` (RW)
///
///   enable rng system reset: 1 not reset, 0 reset
#[repr(transparent)]
pub struct RngRstn {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for RngRstn {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl RngRstn {
    // ======== Field Constants ========

    /// **RNG_RSTN**
    ///
    /// enable rng system reset: 1 not reset, 0 reset
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const RNG_RSTN_OFFSET: u32 = 0;
    pub const RNG_RSTN_MASK: u32 = 0x00000001;
    pub const RNG_RSTN: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **RNG_RSTN** `[0]` (RW)
    ///
    /// enable rng system reset: 1 not reset, 0 reset
    #[inline(always)]
    pub fn rng_rstn(&self) -> bool {
        (self.value.read_bits() & Self::RNG_RSTN_MASK) != 0
    }

    /// Set RNG_RSTN bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_rng_rstn(&self) {
        self.value.modify_bits(|r| r | Self::RNG_RSTN_MASK);
    }

    /// Clear RNG_RSTN bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_rng_rstn(&self) {
        self.value.modify_bits(|r| r & !Self::RNG_RSTN_MASK);
    }
}

/// RNG_RSTN value type for batch read/modify/write operations
///
/// Use `rngrstn.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `rngrstn.write_val(val)`.
#[derive(Clone, Copy)]
pub struct RngRstnVal {
    bits: u32,
}

impl RngRstnVal {
    /// Create from raw bits
    #[inline(always)]
    pub const fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    /// Get the raw bits
    #[inline(always)]
    pub const fn bits(&self) -> u32 {
        self.bits
    }

    /// Create with reset value
    #[inline(always)]
    pub const fn reset_val() -> Self {
        Self { bits: 0x00000001 }
    }

    /// Read **RNG_RSTN** `[0:0]`
    ///
    /// enable rng system reset: 1 not reset, 0 reset
    #[inline(always)]
    pub const fn rng_rstn(&self) -> bool {
        (self.bits & RngRstn::RNG_RSTN_MASK) != 0
    }

    /// Set **RNG_RSTN** `[0:0]`
    ///
    /// enable rng system reset: 1 not reset, 0 reset
    #[inline(always)]
    pub const fn with_rng_rstn(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | RngRstn::RNG_RSTN_MASK
            } else {
                self.bits & !RngRstn::RNG_RSTN_MASK
            },
        }
    }
}

impl Default for RngRstnVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl RngRstn {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> RngRstnVal {
        RngRstnVal::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: RngRstnVal) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(RngRstnVal) -> RngRstnVal>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// RNG_DATE Register
///
/// rng version register
///
/// Address offset: 0x000c
/// Reset value: 0x002504a3
///
/// ## Fields
///
/// - **RNG_DATE** `[30:0]` (RW)
///
///   version
#[repr(transparent)]
pub struct RngDate {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for RngDate {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl RngDate {
    // ======== Field Constants ========

    /// **RNG_DATE**
    ///
    /// version
    ///
    /// Bits `[30:0]`, mask `0x7fffffff`
    pub const RNG_DATE_OFFSET: u32 = 0;
    pub const RNG_DATE_MASK: u32 = 0x7fffffff;

    // ======== Field Accessors ========

    /// **RNG_DATE** `[30:0]` (RW)
    ///
    /// version
    #[inline(always)]
    pub fn rng_date(&self) -> u32 {
        (self.value.read_bits() & Self::RNG_DATE_MASK) >> Self::RNG_DATE_OFFSET
    }

    /// Write **RNG_DATE** `[30:0]` (RW)
    ///
    /// version
    #[inline(always)]
    pub fn write_rng_date(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::RNG_DATE_MASK) | ((value << Self::RNG_DATE_OFFSET) & Self::RNG_DATE_MASK)
        });
    }
}

/// RNG_DATE value type for batch read/modify/write operations
///
/// Use `rngdate.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `rngdate.write_val(val)`.
#[derive(Clone, Copy)]
pub struct RngDateVal {
    bits: u32,
}

impl RngDateVal {
    /// Create from raw bits
    #[inline(always)]
    pub const fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    /// Get the raw bits
    #[inline(always)]
    pub const fn bits(&self) -> u32 {
        self.bits
    }

    /// Create with reset value
    #[inline(always)]
    pub const fn reset_val() -> Self {
        Self { bits: 0x002504a3 }
    }

    /// Read **RNG_DATE** `[30:0]`
    ///
    /// version
    #[inline(always)]
    pub const fn rng_date(&self) -> u32 {
        (self.bits & RngDate::RNG_DATE_MASK) >> RngDate::RNG_DATE_OFFSET
    }

    /// Set **RNG_DATE** `[30:0]`
    ///
    /// version
    #[inline(always)]
    pub const fn with_rng_date(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !RngDate::RNG_DATE_MASK)
                | ((value << RngDate::RNG_DATE_OFFSET) & RngDate::RNG_DATE_MASK),
        }
    }
}

impl Default for RngDateVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl RngDate {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> RngDateVal {
        RngDateVal::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: RngDateVal) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(RngDateVal) -> RngDateVal>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// Register block
#[repr(C)]
pub struct RegisterBlock {
    /// 0x0000
    /// configure rng register
    pub rng_cfg: RngCfg,
    /// 0x0004
    /// rng result register
    pub rng_data: RngData,
    /// 0x0008
    /// rng rstn register
    pub rng_rstn: RngRstn,
    /// 0x000c
    /// rng version register
    pub rng_date: RngDate,
}
