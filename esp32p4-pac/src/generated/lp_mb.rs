//! LP_MB
//! LP mailbox controller (TRM chapter 24)

#![allow(dead_code)]

pub const BASE: u32 = 0x50118000;

/// MB_MESSAGE0 Register
///
/// Message register 0, one 32-bit word per channel
///
/// Address offset: 0x0000
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage0 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage0 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage0 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE0 value type for batch read/modify/write operations
///
/// Use `mbmessage0.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage0.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage0Val {
    bits: u32,
}

impl MbMessage0Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage0::DATA_MASK) >> MbMessage0::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage0::DATA_MASK)
                | ((value << MbMessage0::DATA_OFFSET) & MbMessage0::DATA_MASK),
        }
    }
}

impl Default for MbMessage0Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage0 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage0Val {
        MbMessage0Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage0Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage0Val) -> MbMessage0Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE1 Register
///
/// Message register 1, one 32-bit word per channel
///
/// Address offset: 0x0004
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage1 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage1 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage1 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE1 value type for batch read/modify/write operations
///
/// Use `mbmessage1.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage1.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage1Val {
    bits: u32,
}

impl MbMessage1Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage1::DATA_MASK) >> MbMessage1::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage1::DATA_MASK)
                | ((value << MbMessage1::DATA_OFFSET) & MbMessage1::DATA_MASK),
        }
    }
}

impl Default for MbMessage1Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage1 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage1Val {
        MbMessage1Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage1Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage1Val) -> MbMessage1Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE2 Register
///
/// Message register 2, one 32-bit word per channel
///
/// Address offset: 0x0008
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage2 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage2 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage2 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE2 value type for batch read/modify/write operations
///
/// Use `mbmessage2.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage2.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage2Val {
    bits: u32,
}

impl MbMessage2Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage2::DATA_MASK) >> MbMessage2::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage2::DATA_MASK)
                | ((value << MbMessage2::DATA_OFFSET) & MbMessage2::DATA_MASK),
        }
    }
}

impl Default for MbMessage2Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage2 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage2Val {
        MbMessage2Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage2Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage2Val) -> MbMessage2Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE3 Register
///
/// Message register 3, one 32-bit word per channel
///
/// Address offset: 0x000c
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage3 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage3 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage3 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE3 value type for batch read/modify/write operations
///
/// Use `mbmessage3.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage3.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage3Val {
    bits: u32,
}

impl MbMessage3Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage3::DATA_MASK) >> MbMessage3::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage3::DATA_MASK)
                | ((value << MbMessage3::DATA_OFFSET) & MbMessage3::DATA_MASK),
        }
    }
}

impl Default for MbMessage3Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage3 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage3Val {
        MbMessage3Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage3Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage3Val) -> MbMessage3Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE4 Register
///
/// Message register 4, one 32-bit word per channel
///
/// Address offset: 0x0010
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage4 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage4 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage4 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE4 value type for batch read/modify/write operations
///
/// Use `mbmessage4.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage4.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage4Val {
    bits: u32,
}

impl MbMessage4Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage4::DATA_MASK) >> MbMessage4::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage4::DATA_MASK)
                | ((value << MbMessage4::DATA_OFFSET) & MbMessage4::DATA_MASK),
        }
    }
}

impl Default for MbMessage4Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage4 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage4Val {
        MbMessage4Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage4Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage4Val) -> MbMessage4Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE5 Register
///
/// Message register 5, one 32-bit word per channel
///
/// Address offset: 0x0014
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage5 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage5 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage5 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE5 value type for batch read/modify/write operations
///
/// Use `mbmessage5.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage5.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage5Val {
    bits: u32,
}

impl MbMessage5Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage5::DATA_MASK) >> MbMessage5::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage5::DATA_MASK)
                | ((value << MbMessage5::DATA_OFFSET) & MbMessage5::DATA_MASK),
        }
    }
}

impl Default for MbMessage5Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage5 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage5Val {
        MbMessage5Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage5Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage5Val) -> MbMessage5Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE6 Register
///
/// Message register 6, one 32-bit word per channel
///
/// Address offset: 0x0018
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage6 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage6 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage6 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE6 value type for batch read/modify/write operations
///
/// Use `mbmessage6.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage6.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage6Val {
    bits: u32,
}

impl MbMessage6Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage6::DATA_MASK) >> MbMessage6::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage6::DATA_MASK)
                | ((value << MbMessage6::DATA_OFFSET) & MbMessage6::DATA_MASK),
        }
    }
}

impl Default for MbMessage6Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage6 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage6Val {
        MbMessage6Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage6Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage6Val) -> MbMessage6Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE7 Register
///
/// Message register 7, one 32-bit word per channel
///
/// Address offset: 0x001c
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage7 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage7 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage7 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE7 value type for batch read/modify/write operations
///
/// Use `mbmessage7.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage7.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage7Val {
    bits: u32,
}

impl MbMessage7Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage7::DATA_MASK) >> MbMessage7::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage7::DATA_MASK)
                | ((value << MbMessage7::DATA_OFFSET) & MbMessage7::DATA_MASK),
        }
    }
}

impl Default for MbMessage7Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage7 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage7Val {
        MbMessage7Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage7Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage7Val) -> MbMessage7Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE8 Register
///
/// Message register 8, one 32-bit word per channel
///
/// Address offset: 0x0020
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage8 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage8 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage8 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE8 value type for batch read/modify/write operations
///
/// Use `mbmessage8.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage8.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage8Val {
    bits: u32,
}

impl MbMessage8Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage8::DATA_MASK) >> MbMessage8::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage8::DATA_MASK)
                | ((value << MbMessage8::DATA_OFFSET) & MbMessage8::DATA_MASK),
        }
    }
}

impl Default for MbMessage8Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage8 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage8Val {
        MbMessage8Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage8Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage8Val) -> MbMessage8Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE9 Register
///
/// Message register 9, one 32-bit word per channel
///
/// Address offset: 0x0024
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage9 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage9 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage9 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE9 value type for batch read/modify/write operations
///
/// Use `mbmessage9.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage9.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage9Val {
    bits: u32,
}

impl MbMessage9Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage9::DATA_MASK) >> MbMessage9::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage9::DATA_MASK)
                | ((value << MbMessage9::DATA_OFFSET) & MbMessage9::DATA_MASK),
        }
    }
}

impl Default for MbMessage9Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage9 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage9Val {
        MbMessage9Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage9Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage9Val) -> MbMessage9Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE10 Register
///
/// Message register 10, one 32-bit word per channel
///
/// Address offset: 0x0028
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage10 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage10 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage10 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE10 value type for batch read/modify/write operations
///
/// Use `mbmessage10.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage10.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage10Val {
    bits: u32,
}

impl MbMessage10Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage10::DATA_MASK) >> MbMessage10::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage10::DATA_MASK)
                | ((value << MbMessage10::DATA_OFFSET) & MbMessage10::DATA_MASK),
        }
    }
}

impl Default for MbMessage10Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage10 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage10Val {
        MbMessage10Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage10Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage10Val) -> MbMessage10Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE11 Register
///
/// Message register 11, one 32-bit word per channel
///
/// Address offset: 0x002c
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage11 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage11 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage11 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE11 value type for batch read/modify/write operations
///
/// Use `mbmessage11.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage11.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage11Val {
    bits: u32,
}

impl MbMessage11Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage11::DATA_MASK) >> MbMessage11::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage11::DATA_MASK)
                | ((value << MbMessage11::DATA_OFFSET) & MbMessage11::DATA_MASK),
        }
    }
}

impl Default for MbMessage11Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage11 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage11Val {
        MbMessage11Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage11Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage11Val) -> MbMessage11Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE12 Register
///
/// Message register 12, one 32-bit word per channel
///
/// Address offset: 0x0030
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage12 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage12 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage12 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE12 value type for batch read/modify/write operations
///
/// Use `mbmessage12.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage12.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage12Val {
    bits: u32,
}

impl MbMessage12Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage12::DATA_MASK) >> MbMessage12::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage12::DATA_MASK)
                | ((value << MbMessage12::DATA_OFFSET) & MbMessage12::DATA_MASK),
        }
    }
}

impl Default for MbMessage12Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage12 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage12Val {
        MbMessage12Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage12Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage12Val) -> MbMessage12Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE13 Register
///
/// Message register 13, one 32-bit word per channel
///
/// Address offset: 0x0034
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage13 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage13 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage13 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE13 value type for batch read/modify/write operations
///
/// Use `mbmessage13.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage13.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage13Val {
    bits: u32,
}

impl MbMessage13Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage13::DATA_MASK) >> MbMessage13::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage13::DATA_MASK)
                | ((value << MbMessage13::DATA_OFFSET) & MbMessage13::DATA_MASK),
        }
    }
}

impl Default for MbMessage13Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage13 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage13Val {
        MbMessage13Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage13Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage13Val) -> MbMessage13Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE14 Register
///
/// Message register 14, one 32-bit word per channel
///
/// Address offset: 0x0038
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage14 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage14 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage14 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE14 value type for batch read/modify/write operations
///
/// Use `mbmessage14.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage14.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage14Val {
    bits: u32,
}

impl MbMessage14Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage14::DATA_MASK) >> MbMessage14::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage14::DATA_MASK)
                | ((value << MbMessage14::DATA_OFFSET) & MbMessage14::DATA_MASK),
        }
    }
}

impl Default for MbMessage14Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage14 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage14Val {
        MbMessage14Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage14Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage14Val) -> MbMessage14Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_MESSAGE15 Register
///
/// Message register 15, one 32-bit word per channel
///
/// Address offset: 0x003c
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **DATA** `[31:0]` (RW)
///
///   Message payload
#[repr(transparent)]
pub struct MbMessage15 {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbMessage15 {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbMessage15 {
    // ======== Field Constants ========

    /// **DATA**
    ///
    /// Message payload
    ///
    /// Bits `[31:0]`, mask `0xffffffff`
    pub const DATA_OFFSET: u32 = 0;
    pub const DATA_MASK: u32 = 0xffffffff;

    // ======== Field Accessors ========

    /// **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn data(&self) -> u32 {
        (self.value.read_bits() & Self::DATA_MASK) >> Self::DATA_OFFSET
    }

    /// Write **DATA** `[31:0]` (RW)
    ///
    /// Message payload
    #[inline(always)]
    pub fn write_data(&self, value: u32) {
        self.value.modify_bits(|r| {
            (r & !Self::DATA_MASK) | ((value << Self::DATA_OFFSET) & Self::DATA_MASK)
        });
    }
}

/// MB_MESSAGE15 value type for batch read/modify/write operations
///
/// Use `mbmessage15.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbmessage15.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbMessage15Val {
    bits: u32,
}

impl MbMessage15Val {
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
        Self { bits: 0x00000000 }
    }

    /// Read **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn data(&self) -> u32 {
        (self.bits & MbMessage15::DATA_MASK) >> MbMessage15::DATA_OFFSET
    }

    /// Set **DATA** `[31:0]`
    ///
    /// Message payload
    #[inline(always)]
    pub const fn with_data(self, value: u32) -> Self {
        Self {
            bits: (self.bits & !MbMessage15::DATA_MASK)
                | ((value << MbMessage15::DATA_OFFSET) & MbMessage15::DATA_MASK),
        }
    }
}

impl Default for MbMessage15Val {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbMessage15 {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbMessage15Val {
        MbMessage15Val::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbMessage15Val) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbMessage15Val) -> MbMessage15Val>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_LP_INT_RAW Register
///
/// LP interrupt raw status
///
/// Address offset: 0x0040
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbLpIntRaw {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbLpIntRaw {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbLpIntRaw {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }
}

/// MB_LP_INT_RAW value type for batch read/modify/write operations
///
/// Use `mblpintraw.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mblpintraw.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbLpIntRawVal {
    bits: u32,
}

impl MbLpIntRawVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbLpIntRaw::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE15_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE14_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE13_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE12_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE11_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE10_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE9_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE8_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE7_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE6_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE5_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE4_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE3_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE2_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE1_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntRaw::MESSAGE0_MASK
            } else {
                self.bits & !MbLpIntRaw::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbLpIntRawVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbLpIntRaw {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbLpIntRawVal {
        MbLpIntRawVal::from_bits(self.value.read_bits())
    }
}

/// MB_LP_INT_ST Register
///
/// LP interrupt status after the enable mask
///
/// Address offset: 0x0044
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbLpIntSt {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbLpIntSt {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbLpIntSt {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }
}

/// MB_LP_INT_ST value type for batch read/modify/write operations
///
/// Use `mblpintst.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mblpintst.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbLpIntStVal {
    bits: u32,
}

impl MbLpIntStVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbLpIntSt::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE15_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE14_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE13_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE12_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE11_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE10_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE9_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE8_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE7_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE6_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE5_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE4_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE3_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE2_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE1_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntSt::MESSAGE0_MASK
            } else {
                self.bits & !MbLpIntSt::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbLpIntStVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbLpIntSt {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbLpIntStVal {
        MbLpIntStVal::from_bits(self.value.read_bits())
    }
}

/// MB_LP_INT_ENA Register
///
/// LP interrupt enable
///
/// Address offset: 0x0048
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbLpIntEna {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbLpIntEna {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbLpIntEna {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// Set MESSAGE15 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message15(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE15_MASK);
    }

    /// Clear MESSAGE15 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message15(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE15_MASK);
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// Set MESSAGE14 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message14(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE14_MASK);
    }

    /// Clear MESSAGE14 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message14(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE14_MASK);
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// Set MESSAGE13 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message13(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE13_MASK);
    }

    /// Clear MESSAGE13 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message13(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE13_MASK);
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// Set MESSAGE12 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message12(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE12_MASK);
    }

    /// Clear MESSAGE12 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message12(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE12_MASK);
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// Set MESSAGE11 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message11(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE11_MASK);
    }

    /// Clear MESSAGE11 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message11(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE11_MASK);
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// Set MESSAGE10 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message10(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE10_MASK);
    }

    /// Clear MESSAGE10 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message10(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE10_MASK);
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// Set MESSAGE9 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message9(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE9_MASK);
    }

    /// Clear MESSAGE9 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message9(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE9_MASK);
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// Set MESSAGE8 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message8(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE8_MASK);
    }

    /// Clear MESSAGE8 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message8(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE8_MASK);
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// Set MESSAGE7 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message7(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE7_MASK);
    }

    /// Clear MESSAGE7 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message7(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE7_MASK);
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// Set MESSAGE6 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message6(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE6_MASK);
    }

    /// Clear MESSAGE6 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message6(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE6_MASK);
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// Set MESSAGE5 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message5(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE5_MASK);
    }

    /// Clear MESSAGE5 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message5(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE5_MASK);
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// Set MESSAGE4 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message4(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE4_MASK);
    }

    /// Clear MESSAGE4 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message4(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE4_MASK);
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// Set MESSAGE3 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message3(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE3_MASK);
    }

    /// Clear MESSAGE3 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message3(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE3_MASK);
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// Set MESSAGE2 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message2(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE2_MASK);
    }

    /// Clear MESSAGE2 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message2(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE2_MASK);
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// Set MESSAGE1 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message1(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE1_MASK);
    }

    /// Clear MESSAGE1 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message1(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE1_MASK);
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }

    /// Set MESSAGE0 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message0(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE0_MASK);
    }

    /// Clear MESSAGE0 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message0(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE0_MASK);
    }
}

/// MB_LP_INT_ENA value type for batch read/modify/write operations
///
/// Use `mblpintena.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mblpintena.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbLpIntEnaVal {
    bits: u32,
}

impl MbLpIntEnaVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbLpIntEna::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE15_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE14_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE13_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE12_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE11_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE10_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE9_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE8_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE7_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE6_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE5_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE4_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE3_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE2_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE1_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntEna::MESSAGE0_MASK
            } else {
                self.bits & !MbLpIntEna::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbLpIntEnaVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbLpIntEna {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbLpIntEnaVal {
        MbLpIntEnaVal::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbLpIntEnaVal) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbLpIntEnaVal) -> MbLpIntEnaVal>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_LP_INT_CLR Register
///
/// LP interrupt clear
///
/// Address offset: 0x004c
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbLpIntClr {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbLpIntClr {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbLpIntClr {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }
}

/// MB_LP_INT_CLR value type for batch read/modify/write operations
///
/// Use `mblpintclr.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mblpintclr.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbLpIntClrVal {
    bits: u32,
}

impl MbLpIntClrVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbLpIntClr::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE15_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE14_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE13_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE12_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE11_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE10_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE9_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE8_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE7_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE6_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE5_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE4_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE3_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE2_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE1_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbLpIntClr::MESSAGE0_MASK
            } else {
                self.bits & !MbLpIntClr::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbLpIntClrVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbLpIntClr {
    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbLpIntClrVal) {
        self.value.write_bits(val.bits())
    }
}

/// MB_HP_INT_RAW Register
///
/// HP interrupt raw status
///
/// Address offset: 0x0050
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbHpIntRaw {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbHpIntRaw {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbHpIntRaw {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }
}

/// MB_HP_INT_RAW value type for batch read/modify/write operations
///
/// Use `mbhpintraw.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbhpintraw.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbHpIntRawVal {
    bits: u32,
}

impl MbHpIntRawVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbHpIntRaw::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE15_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE14_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE13_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE12_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE11_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE10_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE9_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE8_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE7_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE6_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE5_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE4_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE3_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE2_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE1_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntRaw::MESSAGE0_MASK
            } else {
                self.bits & !MbHpIntRaw::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbHpIntRawVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbHpIntRaw {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbHpIntRawVal {
        MbHpIntRawVal::from_bits(self.value.read_bits())
    }
}

/// MB_HP_INT_ST Register
///
/// HP interrupt status after the enable mask
///
/// Address offset: 0x0054
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbHpIntSt {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbHpIntSt {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbHpIntSt {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }
}

/// MB_HP_INT_ST value type for batch read/modify/write operations
///
/// Use `mbhpintst.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbhpintst.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbHpIntStVal {
    bits: u32,
}

impl MbHpIntStVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbHpIntSt::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE15_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE14_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE13_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE12_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE11_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE10_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE9_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE8_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE7_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE6_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE5_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE4_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE3_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE2_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE1_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntSt::MESSAGE0_MASK
            } else {
                self.bits & !MbHpIntSt::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbHpIntStVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbHpIntSt {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbHpIntStVal {
        MbHpIntStVal::from_bits(self.value.read_bits())
    }
}

/// MB_HP_INT_ENA Register
///
/// HP interrupt enable
///
/// Address offset: 0x0058
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbHpIntEna {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbHpIntEna {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbHpIntEna {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// Set MESSAGE15 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message15(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE15_MASK);
    }

    /// Clear MESSAGE15 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message15(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE15_MASK);
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// Set MESSAGE14 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message14(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE14_MASK);
    }

    /// Clear MESSAGE14 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message14(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE14_MASK);
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// Set MESSAGE13 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message13(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE13_MASK);
    }

    /// Clear MESSAGE13 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message13(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE13_MASK);
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// Set MESSAGE12 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message12(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE12_MASK);
    }

    /// Clear MESSAGE12 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message12(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE12_MASK);
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// Set MESSAGE11 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message11(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE11_MASK);
    }

    /// Clear MESSAGE11 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message11(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE11_MASK);
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// Set MESSAGE10 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message10(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE10_MASK);
    }

    /// Clear MESSAGE10 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message10(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE10_MASK);
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// Set MESSAGE9 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message9(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE9_MASK);
    }

    /// Clear MESSAGE9 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message9(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE9_MASK);
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// Set MESSAGE8 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message8(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE8_MASK);
    }

    /// Clear MESSAGE8 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message8(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE8_MASK);
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// Set MESSAGE7 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message7(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE7_MASK);
    }

    /// Clear MESSAGE7 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message7(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE7_MASK);
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// Set MESSAGE6 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message6(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE6_MASK);
    }

    /// Clear MESSAGE6 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message6(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE6_MASK);
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// Set MESSAGE5 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message5(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE5_MASK);
    }

    /// Clear MESSAGE5 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message5(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE5_MASK);
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// Set MESSAGE4 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message4(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE4_MASK);
    }

    /// Clear MESSAGE4 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message4(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE4_MASK);
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// Set MESSAGE3 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message3(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE3_MASK);
    }

    /// Clear MESSAGE3 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message3(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE3_MASK);
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// Set MESSAGE2 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message2(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE2_MASK);
    }

    /// Clear MESSAGE2 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message2(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE2_MASK);
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// Set MESSAGE1 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message1(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE1_MASK);
    }

    /// Clear MESSAGE1 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message1(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE1_MASK);
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }

    /// Set MESSAGE0 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_message0(&self) {
        self.value.modify_bits(|r| r | Self::MESSAGE0_MASK);
    }

    /// Clear MESSAGE0 bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_message0(&self) {
        self.value.modify_bits(|r| r & !Self::MESSAGE0_MASK);
    }
}

/// MB_HP_INT_ENA value type for batch read/modify/write operations
///
/// Use `mbhpintena.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbhpintena.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbHpIntEnaVal {
    bits: u32,
}

impl MbHpIntEnaVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbHpIntEna::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE15_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE14_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE13_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE12_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE11_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE10_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE9_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE8_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE7_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE6_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE5_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE4_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE3_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE2_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE1_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntEna::MESSAGE0_MASK
            } else {
                self.bits & !MbHpIntEna::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbHpIntEnaVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbHpIntEna {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbHpIntEnaVal {
        MbHpIntEnaVal::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbHpIntEnaVal) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbHpIntEnaVal) -> MbHpIntEnaVal>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// MB_HP_INT_CLR Register
///
/// HP interrupt clear
///
/// Address offset: 0x005c
/// Reset value: 0x00000000
///
/// ## Fields
///
/// - **MESSAGE15** `[15]` (RW)
///
///   Message 15 was written by the other core
///
/// - **MESSAGE14** `[14]` (RW)
///
///   Message 14 was written by the other core
///
/// - **MESSAGE13** `[13]` (RW)
///
///   Message 13 was written by the other core
///
/// - **MESSAGE12** `[12]` (RW)
///
///   Message 12 was written by the other core
///
/// - **MESSAGE11** `[11]` (RW)
///
///   Message 11 was written by the other core
///
/// - **MESSAGE10** `[10]` (RW)
///
///   Message 10 was written by the other core
///
/// - **MESSAGE9** `[9]` (RW)
///
///   Message 9 was written by the other core
///
/// - **MESSAGE8** `[8]` (RW)
///
///   Message 8 was written by the other core
///
/// - **MESSAGE7** `[7]` (RW)
///
///   Message 7 was written by the other core
///
/// - **MESSAGE6** `[6]` (RW)
///
///   Message 6 was written by the other core
///
/// - **MESSAGE5** `[5]` (RW)
///
///   Message 5 was written by the other core
///
/// - **MESSAGE4** `[4]` (RW)
///
///   Message 4 was written by the other core
///
/// - **MESSAGE3** `[3]` (RW)
///
///   Message 3 was written by the other core
///
/// - **MESSAGE2** `[2]` (RW)
///
///   Message 2 was written by the other core
///
/// - **MESSAGE1** `[1]` (RW)
///
///   Message 1 was written by the other core
///
/// - **MESSAGE0** `[0]` (RW)
///
///   Message 0 was written by the other core
#[repr(transparent)]
pub struct MbHpIntClr {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbHpIntClr {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbHpIntClr {
    // ======== Field Constants ========

    /// **MESSAGE15**
    ///
    /// Message 15 was written by the other core
    ///
    /// Bits `[15:15]`, mask `0x00008000`
    pub const MESSAGE15_OFFSET: u32 = 15;
    pub const MESSAGE15_MASK: u32 = 0x00008000;
    pub const MESSAGE15: u32 = 1 << 15;

    /// **MESSAGE14**
    ///
    /// Message 14 was written by the other core
    ///
    /// Bits `[14:14]`, mask `0x00004000`
    pub const MESSAGE14_OFFSET: u32 = 14;
    pub const MESSAGE14_MASK: u32 = 0x00004000;
    pub const MESSAGE14: u32 = 1 << 14;

    /// **MESSAGE13**
    ///
    /// Message 13 was written by the other core
    ///
    /// Bits `[13:13]`, mask `0x00002000`
    pub const MESSAGE13_OFFSET: u32 = 13;
    pub const MESSAGE13_MASK: u32 = 0x00002000;
    pub const MESSAGE13: u32 = 1 << 13;

    /// **MESSAGE12**
    ///
    /// Message 12 was written by the other core
    ///
    /// Bits `[12:12]`, mask `0x00001000`
    pub const MESSAGE12_OFFSET: u32 = 12;
    pub const MESSAGE12_MASK: u32 = 0x00001000;
    pub const MESSAGE12: u32 = 1 << 12;

    /// **MESSAGE11**
    ///
    /// Message 11 was written by the other core
    ///
    /// Bits `[11:11]`, mask `0x00000800`
    pub const MESSAGE11_OFFSET: u32 = 11;
    pub const MESSAGE11_MASK: u32 = 0x00000800;
    pub const MESSAGE11: u32 = 1 << 11;

    /// **MESSAGE10**
    ///
    /// Message 10 was written by the other core
    ///
    /// Bits `[10:10]`, mask `0x00000400`
    pub const MESSAGE10_OFFSET: u32 = 10;
    pub const MESSAGE10_MASK: u32 = 0x00000400;
    pub const MESSAGE10: u32 = 1 << 10;

    /// **MESSAGE9**
    ///
    /// Message 9 was written by the other core
    ///
    /// Bits `[9:9]`, mask `0x00000200`
    pub const MESSAGE9_OFFSET: u32 = 9;
    pub const MESSAGE9_MASK: u32 = 0x00000200;
    pub const MESSAGE9: u32 = 1 << 9;

    /// **MESSAGE8**
    ///
    /// Message 8 was written by the other core
    ///
    /// Bits `[8:8]`, mask `0x00000100`
    pub const MESSAGE8_OFFSET: u32 = 8;
    pub const MESSAGE8_MASK: u32 = 0x00000100;
    pub const MESSAGE8: u32 = 1 << 8;

    /// **MESSAGE7**
    ///
    /// Message 7 was written by the other core
    ///
    /// Bits `[7:7]`, mask `0x00000080`
    pub const MESSAGE7_OFFSET: u32 = 7;
    pub const MESSAGE7_MASK: u32 = 0x00000080;
    pub const MESSAGE7: u32 = 1 << 7;

    /// **MESSAGE6**
    ///
    /// Message 6 was written by the other core
    ///
    /// Bits `[6:6]`, mask `0x00000040`
    pub const MESSAGE6_OFFSET: u32 = 6;
    pub const MESSAGE6_MASK: u32 = 0x00000040;
    pub const MESSAGE6: u32 = 1 << 6;

    /// **MESSAGE5**
    ///
    /// Message 5 was written by the other core
    ///
    /// Bits `[5:5]`, mask `0x00000020`
    pub const MESSAGE5_OFFSET: u32 = 5;
    pub const MESSAGE5_MASK: u32 = 0x00000020;
    pub const MESSAGE5: u32 = 1 << 5;

    /// **MESSAGE4**
    ///
    /// Message 4 was written by the other core
    ///
    /// Bits `[4:4]`, mask `0x00000010`
    pub const MESSAGE4_OFFSET: u32 = 4;
    pub const MESSAGE4_MASK: u32 = 0x00000010;
    pub const MESSAGE4: u32 = 1 << 4;

    /// **MESSAGE3**
    ///
    /// Message 3 was written by the other core
    ///
    /// Bits `[3:3]`, mask `0x00000008`
    pub const MESSAGE3_OFFSET: u32 = 3;
    pub const MESSAGE3_MASK: u32 = 0x00000008;
    pub const MESSAGE3: u32 = 1 << 3;

    /// **MESSAGE2**
    ///
    /// Message 2 was written by the other core
    ///
    /// Bits `[2:2]`, mask `0x00000004`
    pub const MESSAGE2_OFFSET: u32 = 2;
    pub const MESSAGE2_MASK: u32 = 0x00000004;
    pub const MESSAGE2: u32 = 1 << 2;

    /// **MESSAGE1**
    ///
    /// Message 1 was written by the other core
    ///
    /// Bits `[1:1]`, mask `0x00000002`
    pub const MESSAGE1_OFFSET: u32 = 1;
    pub const MESSAGE1_MASK: u32 = 0x00000002;
    pub const MESSAGE1: u32 = 1 << 1;

    /// **MESSAGE0**
    ///
    /// Message 0 was written by the other core
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const MESSAGE0_OFFSET: u32 = 0;
    pub const MESSAGE0_MASK: u32 = 0x00000001;
    pub const MESSAGE0: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **MESSAGE15** `[15]` (RW)
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub fn message15(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE15_MASK) != 0
    }

    /// **MESSAGE14** `[14]` (RW)
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub fn message14(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE14_MASK) != 0
    }

    /// **MESSAGE13** `[13]` (RW)
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub fn message13(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE13_MASK) != 0
    }

    /// **MESSAGE12** `[12]` (RW)
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub fn message12(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE12_MASK) != 0
    }

    /// **MESSAGE11** `[11]` (RW)
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub fn message11(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE11_MASK) != 0
    }

    /// **MESSAGE10** `[10]` (RW)
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub fn message10(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE10_MASK) != 0
    }

    /// **MESSAGE9** `[9]` (RW)
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub fn message9(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE9_MASK) != 0
    }

    /// **MESSAGE8** `[8]` (RW)
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub fn message8(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE8_MASK) != 0
    }

    /// **MESSAGE7** `[7]` (RW)
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub fn message7(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE7_MASK) != 0
    }

    /// **MESSAGE6** `[6]` (RW)
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub fn message6(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE6_MASK) != 0
    }

    /// **MESSAGE5** `[5]` (RW)
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub fn message5(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE5_MASK) != 0
    }

    /// **MESSAGE4** `[4]` (RW)
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub fn message4(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE4_MASK) != 0
    }

    /// **MESSAGE3** `[3]` (RW)
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub fn message3(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE3_MASK) != 0
    }

    /// **MESSAGE2** `[2]` (RW)
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub fn message2(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE2_MASK) != 0
    }

    /// **MESSAGE1** `[1]` (RW)
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub fn message1(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE1_MASK) != 0
    }

    /// **MESSAGE0** `[0]` (RW)
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub fn message0(&self) -> bool {
        (self.value.read_bits() & Self::MESSAGE0_MASK) != 0
    }
}

/// MB_HP_INT_CLR value type for batch read/modify/write operations
///
/// Use `mbhpintclr.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbhpintclr.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbHpIntClrVal {
    bits: u32,
}

impl MbHpIntClrVal {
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
        Self { bits: 0x00000000 }
    }

    /// Read **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn message15(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE15_MASK) != 0
    }

    /// Read **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn message14(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE14_MASK) != 0
    }

    /// Read **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn message13(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE13_MASK) != 0
    }

    /// Read **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn message12(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE12_MASK) != 0
    }

    /// Read **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn message11(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE11_MASK) != 0
    }

    /// Read **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn message10(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE10_MASK) != 0
    }

    /// Read **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn message9(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE9_MASK) != 0
    }

    /// Read **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn message8(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE8_MASK) != 0
    }

    /// Read **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn message7(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE7_MASK) != 0
    }

    /// Read **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn message6(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE6_MASK) != 0
    }

    /// Read **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn message5(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE5_MASK) != 0
    }

    /// Read **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn message4(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE4_MASK) != 0
    }

    /// Read **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn message3(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE3_MASK) != 0
    }

    /// Read **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn message2(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE2_MASK) != 0
    }

    /// Read **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn message1(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE1_MASK) != 0
    }

    /// Read **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn message0(&self) -> bool {
        (self.bits & MbHpIntClr::MESSAGE0_MASK) != 0
    }

    /// Set **MESSAGE15** `[15:15]`
    ///
    /// Message 15 was written by the other core
    #[inline(always)]
    pub const fn with_message15(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE15_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE15_MASK
            },
        }
    }

    /// Set **MESSAGE14** `[14:14]`
    ///
    /// Message 14 was written by the other core
    #[inline(always)]
    pub const fn with_message14(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE14_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE14_MASK
            },
        }
    }

    /// Set **MESSAGE13** `[13:13]`
    ///
    /// Message 13 was written by the other core
    #[inline(always)]
    pub const fn with_message13(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE13_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE13_MASK
            },
        }
    }

    /// Set **MESSAGE12** `[12:12]`
    ///
    /// Message 12 was written by the other core
    #[inline(always)]
    pub const fn with_message12(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE12_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE12_MASK
            },
        }
    }

    /// Set **MESSAGE11** `[11:11]`
    ///
    /// Message 11 was written by the other core
    #[inline(always)]
    pub const fn with_message11(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE11_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE11_MASK
            },
        }
    }

    /// Set **MESSAGE10** `[10:10]`
    ///
    /// Message 10 was written by the other core
    #[inline(always)]
    pub const fn with_message10(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE10_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE10_MASK
            },
        }
    }

    /// Set **MESSAGE9** `[9:9]`
    ///
    /// Message 9 was written by the other core
    #[inline(always)]
    pub const fn with_message9(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE9_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE9_MASK
            },
        }
    }

    /// Set **MESSAGE8** `[8:8]`
    ///
    /// Message 8 was written by the other core
    #[inline(always)]
    pub const fn with_message8(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE8_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE8_MASK
            },
        }
    }

    /// Set **MESSAGE7** `[7:7]`
    ///
    /// Message 7 was written by the other core
    #[inline(always)]
    pub const fn with_message7(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE7_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE7_MASK
            },
        }
    }

    /// Set **MESSAGE6** `[6:6]`
    ///
    /// Message 6 was written by the other core
    #[inline(always)]
    pub const fn with_message6(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE6_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE6_MASK
            },
        }
    }

    /// Set **MESSAGE5** `[5:5]`
    ///
    /// Message 5 was written by the other core
    #[inline(always)]
    pub const fn with_message5(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE5_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE5_MASK
            },
        }
    }

    /// Set **MESSAGE4** `[4:4]`
    ///
    /// Message 4 was written by the other core
    #[inline(always)]
    pub const fn with_message4(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE4_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE4_MASK
            },
        }
    }

    /// Set **MESSAGE3** `[3:3]`
    ///
    /// Message 3 was written by the other core
    #[inline(always)]
    pub const fn with_message3(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE3_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE3_MASK
            },
        }
    }

    /// Set **MESSAGE2** `[2:2]`
    ///
    /// Message 2 was written by the other core
    #[inline(always)]
    pub const fn with_message2(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE2_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE2_MASK
            },
        }
    }

    /// Set **MESSAGE1** `[1:1]`
    ///
    /// Message 1 was written by the other core
    #[inline(always)]
    pub const fn with_message1(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE1_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE1_MASK
            },
        }
    }

    /// Set **MESSAGE0** `[0:0]`
    ///
    /// Message 0 was written by the other core
    #[inline(always)]
    pub const fn with_message0(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbHpIntClr::MESSAGE0_MASK
            } else {
                self.bits & !MbHpIntClr::MESSAGE0_MASK
            },
        }
    }
}

impl Default for MbHpIntClrVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbHpIntClr {
    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbHpIntClrVal) {
        self.value.write_bits(val.bits())
    }
}

/// MB_REG_CLK_EN Register
///
/// Register clock gate
///
/// Address offset: 0x0060
/// Reset value: 0x00000001
///
/// ## Fields
///
/// - **CLK_EN** `[0]` (RW)
///
///   1: the register clock runs freely; 0: gated
#[repr(transparent)]
pub struct MbRegClkEn {
    value: crate::common::VolatileCell<u32>,
}

impl core::ops::Deref for MbRegClkEn {
    type Target = crate::common::VolatileCell<u32>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl MbRegClkEn {
    // ======== Field Constants ========

    /// **CLK_EN**
    ///
    /// 1: the register clock runs freely; 0: gated
    ///
    /// Bits `[0:0]`, mask `0x00000001`
    pub const CLK_EN_OFFSET: u32 = 0;
    pub const CLK_EN_MASK: u32 = 0x00000001;
    pub const CLK_EN: u32 = 1 << 0;

    // ======== Field Accessors ========

    /// **CLK_EN** `[0]` (RW)
    ///
    /// 1: the register clock runs freely; 0: gated
    #[inline(always)]
    pub fn clk_en(&self) -> bool {
        (self.value.read_bits() & Self::CLK_EN_MASK) != 0
    }

    /// Set CLK_EN bit (RW) - NOT atomic
    #[inline(always)]
    pub fn set_clk_en(&self) {
        self.value.modify_bits(|r| r | Self::CLK_EN_MASK);
    }

    /// Clear CLK_EN bit (RW) - NOT atomic
    #[inline(always)]
    pub fn clr_clk_en(&self) {
        self.value.modify_bits(|r| r & !Self::CLK_EN_MASK);
    }
}

/// MB_REG_CLK_EN value type for batch read/modify/write operations
///
/// Use `mbregclken.read_val()` to read the register into this struct,
/// modify fields with builder methods, then write back with `mbregclken.write_val(val)`.
#[derive(Clone, Copy)]
pub struct MbRegClkEnVal {
    bits: u32,
}

impl MbRegClkEnVal {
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

    /// Read **CLK_EN** `[0:0]`
    ///
    /// 1: the register clock runs freely; 0: gated
    #[inline(always)]
    pub const fn clk_en(&self) -> bool {
        (self.bits & MbRegClkEn::CLK_EN_MASK) != 0
    }

    /// Set **CLK_EN** `[0:0]`
    ///
    /// 1: the register clock runs freely; 0: gated
    #[inline(always)]
    pub const fn with_clk_en(self, value: bool) -> Self {
        Self {
            bits: if value {
                self.bits | MbRegClkEn::CLK_EN_MASK
            } else {
                self.bits & !MbRegClkEn::CLK_EN_MASK
            },
        }
    }
}

impl Default for MbRegClkEnVal {
    fn default() -> Self {
        Self::reset_val()
    }
}

impl MbRegClkEn {
    /// Read the register into a value struct
    #[inline(always)]
    pub fn read_val(&self) -> MbRegClkEnVal {
        MbRegClkEnVal::from_bits(self.value.read_bits())
    }

    /// Write a value struct to the register
    #[inline(always)]
    pub fn write_val(&self, val: MbRegClkEnVal) {
        self.value.write_bits(val.bits())
    }

    /// Modify the register using a value struct
    #[inline(always)]
    pub fn modify_val<F: FnOnce(MbRegClkEnVal) -> MbRegClkEnVal>(&self, f: F) {
        self.write_val(f(self.read_val()))
    }
}

/// Register block
#[repr(C)]
pub struct RegisterBlock {
    /// 0x0000
    /// Message register 0, one 32-bit word per channel
    pub mb_message0: MbMessage0,
    /// 0x0004
    /// Message register 1, one 32-bit word per channel
    pub mb_message1: MbMessage1,
    /// 0x0008
    /// Message register 2, one 32-bit word per channel
    pub mb_message2: MbMessage2,
    /// 0x000c
    /// Message register 3, one 32-bit word per channel
    pub mb_message3: MbMessage3,
    /// 0x0010
    /// Message register 4, one 32-bit word per channel
    pub mb_message4: MbMessage4,
    /// 0x0014
    /// Message register 5, one 32-bit word per channel
    pub mb_message5: MbMessage5,
    /// 0x0018
    /// Message register 6, one 32-bit word per channel
    pub mb_message6: MbMessage6,
    /// 0x001c
    /// Message register 7, one 32-bit word per channel
    pub mb_message7: MbMessage7,
    /// 0x0020
    /// Message register 8, one 32-bit word per channel
    pub mb_message8: MbMessage8,
    /// 0x0024
    /// Message register 9, one 32-bit word per channel
    pub mb_message9: MbMessage9,
    /// 0x0028
    /// Message register 10, one 32-bit word per channel
    pub mb_message10: MbMessage10,
    /// 0x002c
    /// Message register 11, one 32-bit word per channel
    pub mb_message11: MbMessage11,
    /// 0x0030
    /// Message register 12, one 32-bit word per channel
    pub mb_message12: MbMessage12,
    /// 0x0034
    /// Message register 13, one 32-bit word per channel
    pub mb_message13: MbMessage13,
    /// 0x0038
    /// Message register 14, one 32-bit word per channel
    pub mb_message14: MbMessage14,
    /// 0x003c
    /// Message register 15, one 32-bit word per channel
    pub mb_message15: MbMessage15,
    /// 0x0040
    /// LP interrupt raw status
    pub mb_lp_int_raw: MbLpIntRaw,
    /// 0x0044
    /// LP interrupt status after the enable mask
    pub mb_lp_int_st: MbLpIntSt,
    /// 0x0048
    /// LP interrupt enable
    pub mb_lp_int_ena: MbLpIntEna,
    /// 0x004c
    /// LP interrupt clear
    pub mb_lp_int_clr: MbLpIntClr,
    /// 0x0050
    /// HP interrupt raw status
    pub mb_hp_int_raw: MbHpIntRaw,
    /// 0x0054
    /// HP interrupt status after the enable mask
    pub mb_hp_int_st: MbHpIntSt,
    /// 0x0058
    /// HP interrupt enable
    pub mb_hp_int_ena: MbHpIntEna,
    /// 0x005c
    /// HP interrupt clear
    pub mb_hp_int_clr: MbHpIntClr,
    /// 0x0060
    /// Register clock gate
    pub mb_reg_clk_en: MbRegClkEn,
}
