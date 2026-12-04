//! eFuse: chip version, factory MAC and flash/PSRAM calibration data.
//!
//! The eFuse controller latches BLOCK0..BLOCK10 into `EFUSE_RD_*` registers
//! during reset, and the 2nd-stage bootloader leaves them readable. This module
//! is read-only: it never writes the programming registers, so it cannot brick
//! a part by accident.
//!
//! # Features
//!
//! - [`ChipVersion`] with the wafer version, block version, the CPLL frequency
//!   that goes with the die (360 MHz before v3.0, 400 MHz from v3.0) and the
//!   analog PLL divider encoding; the free [`chip_version`] reads the same
//!   without taking the controller
//! - Factory MAC address
//! - Flash type/page size/ECC/power-up delay (BLOCK0)
//! - PSRAM capacity/vendor and package/temperature codes (BLOCK1)
//! - The security fuses: secure boot and its key digest revocation, flash
//!   encryption and its crypt count, what each of the six key blocks is for
//!   ([`KeyPurpose`]), the HUK generation state, and the JTAG/download/print
//!   switches - [`Efuse::secure_boot_enabled`], [`Efuse::key_purpose`] and
//!   friends
//! - [`Efuse::block`] hands out any of the eleven blocks' words raw, which is
//!   what a key digest or an HMAC key would be read through
//! - [`ClockTree::init_from_efuse`](crate::clock::ClockTree::init_from_efuse) and
//!   [`PsramConfig::from_efuse`](crate::psram::PsramConfig::from_efuse) use the
//!   version to pick their defaults
//!
//! # Read protection
//!
//! `RD_DIS` can make BLOCK4..BLOCK10 unreadable; the hardware then returns
//! zeroes, which look exactly like an unburned block. [`Efuse::block_readable`]
//! is the honest answer, so a caller that cares must ask it before trusting a
//! zero word.
//!
//! # Example
//!
//! ```ignore
//! use esp32p4_hal::efuse::Efuse;
//!
//! let dp = Peripherals::take().unwrap();
//! let efuse = Efuse::init(dp.EFUSE);
//!
//! let version = efuse.chip_version();
//! defmt::info!(
//!     "chip v{}.{} (rev {}), cpll {} MHz",
//!     version.major(),
//!     version.minor(),
//!     version.revision(),
//!     version.cpll_hz() / 1_000_000,
//! );
//! defmt::info!("mac {:02x}", efuse.mac());
//! ```

use esp32p4_pac::{EFUSE, efuse};

use crate::clock::{CPLL_360M_HZ, CPLL_400M_HZ};

// BLOCK1 word 2 (`EFUSE_RD_MAC_SYS2_REG`). The TRM marks the word reserved and
// the register map therefore only exposes it as one value; the layout below is the one
// ESP-IDF's eFuse table uses for every ESP32-P4 revision.
const WAFER_VERSION_MINOR_SHIFT: u32 = 0;
const WAFER_VERSION_MINOR_MASK: u32 = 0x0000_000f;
const WAFER_VERSION_MAJOR_LO_SHIFT: u32 = 4;
const WAFER_VERSION_MAJOR_LO_MASK: u32 = 0x0000_0003;
const DISABLE_WAFER_VERSION_MAJOR_SHIFT: u32 = 6;
const BLK_VERSION_MINOR_SHIFT: u32 = 8;
const BLK_VERSION_MINOR_MASK: u32 = 0x0000_0007;
const BLK_VERSION_MAJOR_SHIFT: u32 = 11;
const BLK_VERSION_MAJOR_MASK: u32 = 0x0000_0003;
const PSRAM_CAP_SHIFT: u32 = 13;
const PSRAM_CAP_MASK: u32 = 0x0000_0007;
const TEMP_SHIFT: u32 = 16;
const TEMP_MASK: u32 = 0x0000_0003;
const PSRAM_VENDOR_SHIFT: u32 = 18;
const PSRAM_VENDOR_MASK: u32 = 0x0000_0003;
const PKG_VERSION_SHIFT: u32 = 20;
const PKG_VERSION_MASK: u32 = 0x0000_0007;
const WAFER_VERSION_MAJOR_HI_SHIFT: u32 = 23;
const WAFER_VERSION_MAJOR_HI_MASK: u32 = 0x0000_0001;

/// A chip or block version, major/minor.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ChipVersion {
    major: u8,
    minor: u8,
}

impl ChipVersion {
    /// A version from its parts.
    #[inline]
    pub const fn new(major: u8, minor: u8) -> Self {
        Self { major, minor }
    }

    /// The version encoded in `EFUSE_RD_MAC_SYS2`.
    const fn from_mac_sys2(raw: u32) -> Self {
        let major_lo = (raw >> WAFER_VERSION_MAJOR_LO_SHIFT) & WAFER_VERSION_MAJOR_LO_MASK;
        let major_hi = (raw >> WAFER_VERSION_MAJOR_HI_SHIFT) & WAFER_VERSION_MAJOR_HI_MASK;
        let minor = (raw >> WAFER_VERSION_MINOR_SHIFT) & WAFER_VERSION_MINOR_MASK;
        Self::new(((major_hi << 2) | major_lo) as u8, minor as u8)
    }

    /// The major version (3 for a v3.x die).
    #[inline]
    pub const fn major(self) -> u8 {
        self.major
    }

    /// The minor version (0 for a v3.0 die).
    #[inline]
    pub const fn minor(self) -> u8 {
        self.minor
    }

    /// `major * 100 + minor`, the encoding used by ESP-IDF (`300` for v3.0).
    #[inline]
    pub const fn revision(self) -> u16 {
        self.major as u16 * 100 + self.minor as u16
    }

    /// The CPLL frequency this revision runs at.
    ///
    /// Dies before v3.0 top out at 360 MHz; v3.0 and later configure the CPLL
    /// for 400 MHz.
    #[inline]
    pub const fn cpll_hz(self) -> u32 {
        if self.major >= 3 {
            CPLL_400M_HZ
        } else {
            CPLL_360M_HZ
        }
    }

    /// Whether the analog PLLs encode the multiplier directly.
    ///
    /// Dies up to v0.1 write `multiplier - 4` into `OC_DIV_7_0`, so four is the
    /// lowest multiplier; ECO1 (v1.0) and later write the multiplier itself. On
    /// a v1.3 die 9 selects 360 MHz and 10 selects 400 MHz. [`crate::clock`]
    /// uses this to pick the right value.
    #[inline]
    pub const fn direct_pll_divider(self) -> bool {
        self.revision() > 1
    }
}

/// The wafer version of the die, read from the eFuse registers.
///
/// The registers are latched by reset, so this needs no [`Efuse`] handle; the
/// clock tree uses it to choose the analog PLL divider encoding.
pub fn chip_version() -> ChipVersion {
    // SAFETY: the read has no side effects and the controller is not reset while
    // the program runs.
    let raw = unsafe { EFUSE::steal() }.rd_mac_sys2.read_bits();
    ChipVersion::from_mac_sys2(raw)
}

/// Flash interface width, from `EFUSE_FLASH_TYPE`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum FlashType {
    /// Four data lines (quad).
    FourLine,
    /// Eight data lines (oct).
    EightLine,
}

/// The eFuse controller, owning the PAC peripheral.
///
/// Create once with [`Efuse::init`]; all methods take `&self`, so a stolen
/// handle can also read the latched registers from an interrupt.
/// What a burn did.
#[cfg(feature = "efuse-burn")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Burn {
    /// Staged into the program registers and written to the mirror; the fuses
    /// were not touched because burning is not armed.
    Simulated,
    /// Programmed into the fuses and read back.
    Hardware,
}

/// Why a burn was refused.
#[cfg(feature = "efuse-burn")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BurnError {
    /// Not a block this chip has.
    Block,
    /// Fuses only ever go from 0 to 1, and this data would have cleared a bit.
    NotOnlyZeros,
    /// The block's `KEY_PURPOSE` field is write-protected, so the block is no
    /// longer reservable.
    Protected,
    /// The fuses did not read back the value that was programmed.
    Verify,
}

/// `CONF.OP_CODE` values, from ESP-IDF's `efuse_defs.h`.
#[cfg(feature = "efuse-burn")]
const WRITE_OP_CODE: u32 = 0x5a5a;
#[cfg(feature = "efuse-burn")]
const READ_OP_CODE: u32 = 0x5aa5;

/// Program registers, relative to the block's base.
#[cfg(feature = "efuse-burn")]
const PGM_DATA0: usize = 0x000;
#[cfg(feature = "efuse-burn")]
const PGM_CHECK_VALUE0: usize = 0x020;

// The ROM's own Reed-Solomon checksum and program-register clear, the same two
// calls ESP-IDF's `efuse_hal_rs_calculate` and
// `efuse_hal_clear_program_registers` make.
#[cfg(feature = "efuse-burn")]
unsafe extern "C" {
    #[link_name = "ets_efuse_rs_calculate"]
    fn rom_rs_calculate(data: *const u8, rs: *mut u8);
    #[link_name = "ets_efuse_clear_program_registers"]
    fn rom_clear_program_registers();
}

/// What a key block is for, as the four-bit `KEY_PURPOSE_n` field encodes it.
///
/// ESP-IDF's list goes up to 18, but a `KEY_PURPOSE_n` field is four bits wide,
/// so anything above [`KeyPurpose::XtsAes128PsramKey`] cannot be programmed on
/// this chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum KeyPurpose {
    /// Free for software to use.
    User,
    /// ECDSA private key on P-256.
    EcdsaP256,
    /// First half of an XTS-AES-256 flash/PSRAM key.
    XtsAes256Key1,
    /// Second half of an XTS-AES-256 flash/PSRAM key.
    XtsAes256Key2,
    /// Whole XTS-AES-128 key.
    XtsAes128Key,
    /// HMAC key for the downstream (block-to-block) mode, all users.
    HmacDownAll,
    /// HMAC key that gates JTAG.
    HmacDownJtag,
    /// HMAC key for the digital-signature peripheral.
    HmacDownDigitalSignature,
    /// HMAC key for the upstream (software) mode.
    HmacUp,
    /// Secure boot key digest slot 0.
    SecureBootDigest0,
    /// Secure boot key digest slot 1.
    SecureBootDigest1,
    /// Secure boot key digest slot 2.
    SecureBootDigest2,
    /// Key manager initial key.
    KeyManagerInit,
    /// First half of a PSRAM-only XTS-AES-256 key.
    XtsAes256PsramKey1,
    /// Second half of a PSRAM-only XTS-AES-256 key.
    XtsAes256PsramKey2,
    /// Whole PSRAM-only XTS-AES-128 key.
    XtsAes128PsramKey,
}

impl KeyPurpose {
    /// The four-bit `KEY_PURPOSE_n` code this purpose is written as.
    pub const fn code(self) -> u8 {
        match self {
            Self::User => 0,
            Self::EcdsaP256 => 1,
            Self::XtsAes256Key1 => 2,
            Self::XtsAes256Key2 => 3,
            Self::XtsAes128Key => 4,
            Self::HmacDownAll => 5,
            Self::HmacDownJtag => 6,
            Self::HmacDownDigitalSignature => 7,
            Self::HmacUp => 8,
            Self::SecureBootDigest0 => 9,
            Self::SecureBootDigest1 => 10,
            Self::SecureBootDigest2 => 11,
            Self::KeyManagerInit => 12,
            Self::XtsAes256PsramKey1 => 13,
            Self::XtsAes256PsramKey2 => 14,
            Self::XtsAes128PsramKey => 15,
        }
    }

    /// Decodes a `KEY_PURPOSE_n` field.
    pub const fn from_code(code: u8) -> Self {
        match code {
            0 => Self::User,
            1 => Self::EcdsaP256,
            2 => Self::XtsAes256Key1,
            3 => Self::XtsAes256Key2,
            4 => Self::XtsAes128Key,
            5 => Self::HmacDownAll,
            6 => Self::HmacDownJtag,
            7 => Self::HmacDownDigitalSignature,
            8 => Self::HmacUp,
            9 => Self::SecureBootDigest0,
            10 => Self::SecureBootDigest1,
            11 => Self::SecureBootDigest2,
            12 => Self::KeyManagerInit,
            13 => Self::XtsAes256PsramKey1,
            14 => Self::XtsAes256PsramKey2,
            _ => Self::XtsAes128PsramKey,
        }
    }
}

/// Blocks the controller latches, and where each one starts in the read
/// registers.
///
/// BLOCK0 and BLOCK1 are six words (`WR_DIS` + five `RD_REPEAT_DATA`, and the
/// MAC/system words), the rest are eight. The offsets come from ESP-IDF's
/// `range_read_addr_blocks`; they run on contiguously.
pub const BLOCK_COUNT: usize = 11;
const BLOCK_LAYOUT: [(usize, usize); BLOCK_COUNT] = [
    (0x02c, 6),
    (0x044, 6),
    (0x05c, 8),
    (0x07c, 8),
    (0x09c, 8),
    (0x0bc, 8),
    (0x0dc, 8),
    (0x0fc, 8),
    (0x11c, 8),
    (0x13c, 8),
    (0x15c, 8),
];

/// First key block, which is also the first block `RD_DIS` can cover.
const BLOCK_KEY0: usize = 4;

pub struct Efuse {
    efuse: EFUSE,
    /// RAM copy of the eleven blocks, kept when the burn path is compiled in.
    ///
    /// Reads go here instead of the read registers, exactly like ESP-IDF's
    /// `CONFIG_EFUSE_VIRTUAL`: a simulated burn changes the mirror and nothing
    /// else, so the same code that would program the fuses can be exercised
    /// without touching them.
    #[cfg(feature = "efuse-burn")]
    mirror: [[u32; 8]; BLOCK_COUNT],
    /// The second switch: only a burn with this set writes `PGM_CMD`.
    #[cfg(feature = "efuse-burn")]
    armed: bool,
}

impl Efuse {
    /// One word of a block as the driver sees it.
    ///
    /// With `efuse-burn` compiled in this is the RAM mirror, which starts as a
    /// copy of the hardware and only changes when something is burned (into the
    /// mirror, or into the fuses when burning is armed). Without it, this is the
    /// hardware read register.
    #[inline]
    fn word(&self, block: usize, index: usize) -> u32 {
        #[cfg(feature = "efuse-burn")]
        {
            self.mirror[block][index]
        }
        #[cfg(not(feature = "efuse-burn"))]
        {
            self.hardware_word(block, index)
        }
    }

    /// One word straight out of the read registers, mirror or not.
    fn hardware_word(&self, block: usize, index: usize) -> u32 {
        let (offset, _) = BLOCK_LAYOUT[block];
        // SAFETY: `offset` is the block's base inside the eFuse register file.
        unsafe {
            core::ptr::read_volatile(
                (EFUSE::PTR as *const u8)
                    .add(offset + index * 4)
                    .cast::<u32>(),
            )
        }
    }

    /// Take ownership of the eFuse controller.
    ///
    /// The registers are already loaded by reset/bootloader, so there is no
    /// clock or timing setup to do here.
    #[inline]
    pub fn init(efuse: EFUSE) -> Self {
        #[cfg(feature = "efuse-burn")]
        {
            let mut this = Self {
                efuse,
                mirror: [[0; 8]; BLOCK_COUNT],
                armed: false,
            };
            this.refill_mirror();
            this
        }
        #[cfg(not(feature = "efuse-burn"))]
        {
            Self { efuse }
        }
    }

    /// Copies the read registers into the mirror.
    #[cfg(feature = "efuse-burn")]
    fn refill_mirror(&mut self) {
        for (block, (_, words)) in BLOCK_LAYOUT.iter().enumerate() {
            for index in 0..*words {
                self.mirror[block][index] = self.hardware_word(block, index);
            }
        }
    }

    /// Obtain a handle without ownership checks.
    ///
    /// # Safety
    ///
    /// The caller must ensure no other handle to the same peripheral is used
    /// concurrently. Reads are side-effect free, so this is safe to call from an
    /// ISR once [`Efuse::init`] has run.
    #[inline]
    pub const unsafe fn steal() -> crate::Steal<Self> {
        crate::Steal(Self {
            efuse: unsafe { EFUSE::steal() },
            #[cfg(feature = "efuse-burn")]
            mirror: [[0; 8]; BLOCK_COUNT],
            #[cfg(feature = "efuse-burn")]
            armed: false,
        })
    }

    /// The underlying register block.
    #[inline]
    pub fn regs(&self) -> &efuse::RegisterBlock {
        &self.efuse
    }

    /// Give the PAC peripheral back.
    #[inline]
    pub fn release(self) -> EFUSE {
        self.efuse
    }

    /// The wafer version of the die.
    #[inline]
    pub fn chip_version(&self) -> ChipVersion {
        ChipVersion::from_mac_sys2(self.word(1, 2))
    }

    /// Whether software may ignore the major version check.
    #[inline]
    pub fn disable_chip_version_check(&self) -> bool {
        (self.word(1, 2) >> DISABLE_WAFER_VERSION_MAJOR_SHIFT) & 1 != 0
    }

    /// The BLOCK2 version, i.e. the layout version of the system-data block.
    #[inline]
    pub fn block_version(&self) -> ChipVersion {
        let raw = self.word(1, 2);
        let major = (raw >> BLK_VERSION_MAJOR_SHIFT) & BLK_VERSION_MAJOR_MASK;
        let minor = (raw >> BLK_VERSION_MINOR_SHIFT) & BLK_VERSION_MINOR_MASK;
        ChipVersion::new(major as u8, minor as u8)
    }

    /// `LP_DCDC_DBIAS_VOL_GAP`: how far the LP rail's bias sits from the DC-DC
    /// rail's, as the factory trimmed this die.
    ///
    /// Bit 4 is the sign (1 = lower), bits [3:0] the magnitude. The PVT
    /// auto-bias needs it for the HP/LP gap it programs.
    #[inline]
    pub fn lp_dcdc_dbias_vol_gap(&self) -> u32 {
        (self.word(1, 5) >> 5) & 0x1f
    }

    /// The factory MAC address, in transmission order.
    ///
    /// `RD_MAC_SYS1.MAC_1` holds the first two octets and `RD_MAC_SYS0.MAC_0`
    /// the last four, both with the first octet in the most significant byte —
    /// the layout ESP-IDF's `esp_efuse_mac_get_default` swizzles the same way.
    /// Reading the words as little-endian yields the address reversed.
    #[inline]
    pub fn mac(&self) -> [u8; 6] {
        let high = self.word(1, 1);
        let low = self.word(1, 0);
        [
            (high >> 8) as u8,
            high as u8,
            (low >> 24) as u8,
            (low >> 16) as u8,
            (low >> 8) as u8,
            low as u8,
        ]
    }

    /// Package version code (`EFUSE_PKG_VERSION`).
    #[inline]
    pub fn package_version(&self) -> u32 {
        (self.word(1, 2) >> PKG_VERSION_SHIFT) & PKG_VERSION_MASK
    }

    /// Raw PSRAM capacity code.
    ///
    /// The 3-bit encoding depends on the PSRAM vendor; the TRM does not publish
    /// the table, so this returns the code rather than a byte count.
    #[inline]
    pub fn psram_capacity_code(&self) -> u32 {
        (self.word(1, 2) >> PSRAM_CAP_SHIFT) & PSRAM_CAP_MASK
    }

    /// Raw PSRAM vendor code.
    #[inline]
    pub fn psram_vendor(&self) -> u32 {
        (self.word(1, 2) >> PSRAM_VENDOR_SHIFT) & PSRAM_VENDOR_MASK
    }

    /// Raw temperature-range code.
    #[inline]
    pub fn temperature_code(&self) -> u32 {
        (self.word(1, 2) >> TEMP_SHIFT) & TEMP_MASK
    }

    /// Flash interface width.
    #[inline]
    pub fn flash_type(&self) -> FlashType {
        if self.word(0, 3) & 0x0080_0000 != 0 {
            FlashType::EightLine
        } else {
            FlashType::FourLine
        }
    }

    /// Raw flash page-size code (`EFUSE_FLASH_PAGE_SIZE`).
    #[inline]
    pub fn flash_page_size_code(&self) -> u32 {
        (self.word(0, 3) >> 24) & 0x3
    }

    /// Whether the bootloader uses ECC when reading the flash.
    #[inline]
    pub fn flash_ecc_enabled(&self) -> bool {
        self.word(0, 3) & 0x0400_0000 != 0
    }

    /// One block's words as the controller latched them.
    ///
    /// Blocks shorter than eight words are zero-filled. Returns `None` for a
    /// block number the chip does not have. A read-protected block reads as
    /// zeroes - check [`block_readable`](Self::block_readable) before believing
    /// a zero.
    pub fn block(&self, block: usize) -> Option<[u32; 8]> {
        let (_, words) = *BLOCK_LAYOUT.get(block)?;
        let mut out = [0u32; 8];
        for (index, word) in out.iter_mut().enumerate().take(words) {
            *word = self.word(block, index);
        }
        Some(out)
    }

    /// `RD_DIS`: bit `i` makes BLOCK`4 + i` unreadable.
    #[inline]
    pub fn read_disabled(&self) -> u32 {
        self.word(0, 1) & 0x7f
    }

    /// `WR_DIS`: bit `n` blocks programming the `n`-th write-protectable fuse.
    #[inline]
    pub fn write_disabled(&self) -> u32 {
        self.word(0, 0)
    }

    /// Whether `block` can still be read.
    ///
    /// Only BLOCK4..BLOCK10 can be read-protected; every other block is always
    /// readable and this returns `true`.
    #[inline]
    pub fn block_readable(&self, block: usize) -> bool {
        if block < BLOCK_KEY0 {
            return true;
        }
        let bit = block - BLOCK_KEY0;
        bit >= 7 || self.read_disabled() & (1 << bit) == 0
    }

    /// What key block `key` (0..=5, which is BLOCK4..BLOCK9) is reserved for.
    #[inline]
    pub fn key_purpose(&self, key: usize) -> Option<KeyPurpose> {
        if key >= 6 {
            return None;
        }
        let bit = 88 + key * 4;
        let word = match bit / 32 {
            2 => self.word(0, 2),
            3 => self.word(0, 3),
            _ => return None,
        };
        let code = ((word >> (bit % 32)) & 0xf) as u8;
        Some(KeyPurpose::from_code(code))
    }

    /// Whether secure boot is enabled.
    #[inline]
    pub fn secure_boot_enabled(&self) -> bool {
        (self.word(0, 3) >> 20) & 1 != 0
    }

    /// Whether secure boot uses SHA-384 rather than SHA-256.
    #[inline]
    pub fn secure_boot_sha384(&self) -> bool {
        (self.word(0, 5) >> 19) & 1 != 0
    }

    /// Whether secure boot key digest `slot` (0..=2) was revoked.
    #[inline]
    pub fn secure_boot_key_revoked(&self, slot: usize) -> Option<bool> {
        if slot >= 3 {
            return None;
        }
        Some((self.word(0, 2) >> (21 + slot)) & 1 != 0)
    }

    /// Whether flash encryption is on.
    ///
    /// `SPI_BOOT_CRYPT_CNT` is the switch and it flips meaning with an odd
    /// number of bits: 0, 3 and 7 say off, 1 says on, and so on.
    #[inline]
    pub fn flash_encryption_enabled(&self) -> bool {
        self.flash_crypt_count() & 1 != 0
    }

    /// The raw `SPI_BOOT_CRYPT_CNT` field, which counts how often encryption was
    /// toggled.
    #[inline]
    pub fn flash_crypt_count(&self) -> u32 {
        (self.word(0, 2) >> 18) & 0x7
    }

    /// `HUK_GEN_STATE`: the bits that say whether the key manager may generate a
    /// HUK. An odd number of them set means the generate mode is invalid.
    #[inline]
    pub fn huk_gen_state(&self) -> u32 {
        (self.word(0, 1) >> 26) & 0x1f
    }

    /// Whether the JTAG pads are disabled for good (`DIS_PAD_JTAG`).
    #[inline]
    pub fn pad_jtag_disabled(&self) -> bool {
        (self.word(0, 1) >> 19) & 1 != 0
    }

    /// Whether the USB Serial/JTAG port can no longer switch to JTAG
    /// (`DIS_USB_JTAG`).
    #[inline]
    pub fn usb_jtag_disabled(&self) -> bool {
        (self.word(0, 1) >> 9) & 1 != 0
    }

    /// `SOFT_DIS_JTAG`: odd values disable JTAG in a way the HMAC block can undo.
    #[inline]
    pub fn soft_jtag_disable_bits(&self) -> u32 {
        (self.word(0, 1) >> 16) & 0x7
    }

    /// Whether "direct boot" (running an image straight from flash without a
    /// second-stage bootloader) is disabled (`DIS_DIRECT_BOOT`).
    #[inline]
    pub fn direct_boot_disabled(&self) -> bool {
        (self.word(0, 4) >> 1) & 1 != 0
    }

    /// Whether the ROM's security download mode is enabled
    /// (`ENABLE_SECURITY_DOWNLOAD`).
    #[inline]
    pub fn security_download_enabled(&self) -> bool {
        (self.word(0, 4) >> 5) & 1 != 0
    }

    /// `UART_PRINT_CONTROL`: 0/1/2/3 as the manual defines them.
    #[inline]
    pub fn uart_print_control(&self) -> u32 {
        (self.word(0, 4) >> 6) & 0x3
    }

    /// Flash power-up wait time in milliseconds.
    ///
    /// Values below 15 are used as programmed; 15 and above mean the fixed
    /// 30 ms wait.
    #[inline]
    pub fn flash_power_up_delay_ms(&self) -> u32 {
        let code = (self.word(0, 3) >> 28) & 0xf;
        if code < 15 { code } else { 30 }
    }
}

/// The burn path, compiled only with the `efuse-burn` feature.
///
/// Two switches stand between this code and a one-way change to the part:
///
/// 1. the `efuse-burn` cargo feature, without which none of it exists;
/// 2. [`Efuse::arm_hardware_burn`], which starts `false` on every boot.
///
/// With only the first one, [`Efuse::burn`] stages the program registers, runs
/// the Reed-Solomon checksum, writes the mirror and stops - the same shape as
/// ESP-IDF's `CONFIG_EFUSE_VIRTUAL`. Nothing reaches `PGM_CMD`.
#[cfg(feature = "efuse-burn")]
impl Efuse {
    /// Arms hardware burning until [`disarm_hardware_burn`](Self::disarm_hardware_burn)
    /// or the next reset.
    ///
    /// A fuse can only be taken from 0 to 1, and a burned key block cannot be
    /// erased. Arm this only when you mean to spend a block.
    pub fn arm_hardware_burn(&mut self) {
        self.armed = true;
    }

    /// Puts the switch back to "simulate only".
    pub fn disarm_hardware_burn(&mut self) {
        self.armed = false;
    }

    /// Whether [`burn`](Self::burn) would program the fuses.
    #[inline]
    pub fn hardware_burn_armed(&self) -> bool {
        self.armed
    }

    /// One block straight out of the read registers, ignoring the mirror.
    ///
    /// This is how a caller checks that a simulated burn did not reach the
    /// hardware.
    pub fn block_hardware(&self, block: usize) -> Option<[u32; 8]> {
        BLOCK_LAYOUT.get(block)?;
        Some(self.hardware_block(block))
    }

    /// Reserves key block `key` for `purpose`, the way IDF's
    /// `esp_efuse_set_key_purpose` does.
    ///
    /// This goes through [`burn`](Self::burn), so it is simulated unless burning
    /// is armed.
    pub fn burn_key_purpose(
        &mut self,
        key: usize,
        purpose: KeyPurpose,
    ) -> Result<Burn, BurnError> {
        if key >= 6 {
            return Err(BurnError::Block);
        }
        let mut block0 = self.block(0).ok_or(BurnError::Block)?;
        let bit = 88 + key * 4;
        block0[bit / 32] |= u32::from(purpose.code()) << (bit % 32);
        self.burn(0, block0)
    }

    /// Re-reads the fuses into the mirror, dropping any simulated burn.
    pub fn refill_from_hardware(&mut self) {
        self.refill_mirror();
    }

    /// Stages `data` for `block` and applies it to the mirror.
    ///
    /// `data` has to be a superset of what the block holds: bits only go from 0
    /// to 1. With burning disarmed the program registers are staged and the
    /// mirror updated, and `Burn::Simulated` comes back; with it armed the fuses
    /// are programmed, read back and verified, which is `Burn::Hardware`.
    pub fn burn(&mut self, block: usize, data: [u32; 8]) -> Result<Burn, BurnError> {
        if block >= BLOCK_COUNT {
            return Err(BurnError::Block);
        }
        let current = self.block(block).ok_or(BurnError::Block)?;
        // A fuse can go from 0 to 1 and never back, so the new value has to keep
        // every bit the block already has.
        if (0..8).any(|index| current[index] & !data[index] != 0) {
            return Err(BurnError::NotOnlyZeros);
        }
        if self.purpose_write_protected(block) {
            return Err(BurnError::Protected);
        }

        self.stage(block, &data);

        if !self.armed {
            self.clear_program_registers();
            self.mirror[block] = data;
            return Ok(Burn::Simulated);
        }

        self.program(block);
        self.read_fuses();
        let readback = self.hardware_block(block);
        if (0..8).any(|index| readback[index] & data[index] != data[index]) {
            return Err(BurnError::Verify);
        }
        self.mirror[block] = data;
        Ok(Burn::Hardware)
    }

    /// Loads the program registers, including the RS checksum BLOCK1..BLOCK10
    /// carry.
    ///
    /// BLOCK0 is plain bits; every other block has twelve Reed-Solomon bytes
    /// computed over its 32 data bytes, which the ROM does for us. The checksum
    /// reads the staged program registers, exactly as ESP-IDF's
    /// `efuse_hal_rs_calculate` does.
    fn stage(&self, block: usize, data: &[u32; 8]) {
        for (index, word) in data.iter().enumerate() {
            // SAFETY: the program registers are eight consecutive words from
            // `PGM_DATA0`.
            unsafe {
                core::ptr::write_volatile(
                    (EFUSE::PTR as *mut u8)
                        .add(PGM_DATA0 + index * 4)
                        .cast::<u32>(),
                    *word,
                );
            }
        }

        if block != 0 {
            let mut checksum = [0u8; 12];
            // SAFETY: the ROM reads the 32 staged bytes and writes 12 bytes into
            // the buffer above; both stay inside this frame.
            unsafe {
                rom_rs_calculate((EFUSE::PTR as *const u8).add(PGM_DATA0), checksum.as_mut_ptr());
            }
            for (index, byte) in checksum.iter().enumerate() {
                // SAFETY: `PGM_CHECK_VALUE0..2` are twelve bytes, matching the
                // ROM's output.
                unsafe {
                    core::ptr::write_volatile(
                        (EFUSE::PTR as *mut u8)
                            .add(PGM_CHECK_VALUE0 + index)
                            .cast::<u8>(),
                        *byte,
                    );
                }
            }
        }
    }

    /// Programs one block: write op code, block number plus `PGM_CMD`, wait,
    /// then clear the staging registers.
    fn program(&self, block: usize) {
        self.efuse.conf.write_op_code(WRITE_OP_CODE);
        self.efuse.cmd.write_blk_num(block as u32);
        self.efuse.cmd.set_pgm_cmd();
        crate::spin::spin_wait("efuse program", || !self.efuse.cmd.pgm_cmd());
        self.clear_program_registers();
    }

    /// Re-latches the read registers, which is what ESP-IDF's `efuse_hal_read`
    /// does; the ROM asks for the poll twice because of a hardware erratum.
    fn read_fuses(&self) {
        self.efuse.conf.write_op_code(READ_OP_CODE);
        self.efuse.cmd.set_read_cmd();
        crate::spin::spin_wait("efuse read", || !self.efuse.cmd.read_cmd());
        crate::spin::spin_wait("efuse read again", || !self.efuse.cmd.read_cmd());
    }

    fn clear_program_registers(&self) {
        // SAFETY: zeroes the program and checksum registers; no command follows.
        unsafe { rom_clear_program_registers() }
    }

    /// One block straight out of the read registers, mirror aside.
    fn hardware_block(&self, block: usize) -> [u32; 8] {
        let mut out = [0u32; 8];
        for (index, word) in out.iter_mut().enumerate() {
            *word = self.hardware_word(block, index);
        }
        out
    }

    /// Whether the `KEY_PURPOSE` field of a key block is write-protected.
    ///
    /// `WR_DIS` has one bit per protectable field; for the key blocks that bit
    /// also covers the purpose field, which is what ESP-IDF's
    /// `esp_efuse_get_key_dis_write` checks. Other blocks are left to the
    /// caller: the burn still refuses to change bits back to zero, which is the
    /// damage that matters.
    fn purpose_write_protected(&self, block: usize) -> bool {
        if !(BLOCK_KEY0..BLOCK_KEY0 + 6).contains(&block) {
            return false;
        }
        let key = block - BLOCK_KEY0;
        self.write_disabled() & (1 << (8 + key)) != 0
    }
}
