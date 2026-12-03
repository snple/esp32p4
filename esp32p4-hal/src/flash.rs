//! Reading, erasing and programming the flash chip.
//!
//! Code and constants reach the flash through the cache without this driver; what
//! it adds is everything that has to *drive the chip*: [`Flash::read`],
//! [`Flash::erase_sector`] and [`Flash::write`].
//!
//! # Why the ROM
//!
//! The chip is driven by the flash driver that ships in the mask ROM — the one the
//! 2nd-stage bootloader uses, and the one ESP-IDF uses itself when
//! `CONFIG_SPI_FLASH_ROM_IMPL` is set. The bootloader fills in the ROM's
//! `rom_spiflash_legacy_data` structure (chip id, sizes, page length), and every
//! call below works off it, so [`Flash::init`] configures nothing and instead
//! checks that the bootloader did its part.
//!
//! Writing a driver against the MSPI registers was tried first and only half
//! worked: `FLASH_RDID`, `FLASH_RDSR` and `FLASH_SE` answered, but no data phase
//! ever moved a byte in either direction and `FLASH_PP` programmed nothing. See
//! the "MSPI 与 flash 写" section of `docs/usage.md` for everything that was ruled
//! out. The ROM does all of it correctly on the same controller.
//!
//! # The address limit
//!
//! The ROM's commands carry 24-bit addresses, so the reachable range is the first
//! 16 MiB: on this 32 MiB part an operation at `0x1FFF000` lands at `0xFFF000`
//! (measured). ESP-IDF's own driver switches to the four-byte-address opcodes
//! (`0x12`, `0x21`, `0x13`) above that; this driver refuses the address rather
//! than silently wrapping.
//!
//! # Running with the cache stopped
//!
//! The chip shares its pads with the cache, so every operation stops the L2 cache
//! ([`cache::suspend`]) and runs from RAM (`#[ramfunc]`), like ESP-IDF's
//! `spi_flash_disable_interrupts_caches_and_other_cpu`. Data is staged through a
//! stack buffer, so callers may pass `include_bytes!` data or any other slice that
//! itself lives in flash.
//!
//! ```ignore
//! let flash = Flash::init(dp.SPI1);
//! flash.erase_sector(0x100_000);
//! flash.write(0x100_000, b"sixteen bytes...")?;
//! let mut back = [0u8; 16];
//! flash.read(0x100_000, &mut back);
//! ```
//!
//! # What is not here
//!
//! - **No partition table**: offsets and bytes only.
//! - **No write protection handling**: [`Flash::info`] reports the status mask, but
//!   block protection is never cleared.
//! - **No four-byte addressing**, no OTA, no encryption, no suspend of an
//!   in-progress erase.

use esp32p4_pac::SPI1;

use crate::cache;

/// Bytes in an erase sector on every chip this driver supports.
pub const SECTOR_BYTES: u32 = 4 * 1024;

/// Largest offset an operation may touch, from the ROM's 24-bit addresses.
pub const MAX_OFFSET: u32 = 16 * 1024 * 1024;

/// Bytes staged per ROM call.
const BURST_BYTES: usize = 64;

/// The ROM's `esp_rom_spiflash_chip_t`: what the bootloader detected.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Info {
    /// JEDEC identification, three bytes in the low bits.
    pub device_id: u32,
    /// Chip size in bytes.
    pub chip_size: u32,
    /// Block erase size.
    pub block_size: u32,
    /// Sector erase size.
    pub sector_size: u32,
    /// Page program size.
    pub page_size: u32,
    /// Status-register bits that are meaningful.
    pub status_mask: u32,
}

/// A stack buffer the ROM can read and write four bytes at a time.
#[repr(align(4))]
struct Staging([u8; BURST_BYTES]);

// The ROM's entry points, addressed by `esp32p4-rt/link.x`.
unsafe extern "C" {
    /// The ROM's flash description, a pointer the bootloader fills in.
    static mut rom_spiflash_legacy_data: *mut Info;
    /// Erases one sector, given its number (`offset / sector_size`).
    fn esp_rom_spiflash_erase_sector(sector: u32) -> i32;
    /// Programs up to a page, four bytes at a time.
    fn esp_rom_spiflash_write(address: u32, source: *const u32, len: i32) -> i32;
    /// Reads into a word-aligned buffer.
    fn esp_rom_spiflash_read(address: u32, destination: *mut u32, len: i32) -> i32;
    /// Waits for the chip to finish an erase or a program.
    fn esp_rom_spiflash_wait_idle(chip: *const Info) -> i32;
}

/// The flash chip.
pub struct Flash {
    spi: SPI1,
    info: Info,
}

impl Flash {
    /// Takes ownership of the MSPI controller and reads back what the bootloader
    /// detected.
    ///
    /// Panics when the ROM's description is empty, which means the program was not
    /// started by the ESP-IDF 2nd-stage bootloader and nothing configured the
    /// controller for chip commands.
    pub fn init(spi: SPI1) -> Self {
        // SAFETY: the pointer is the ROM's own; it is either null or a struct the
        // bootloader wrote before jumping here.
        let info = unsafe {
            let pointer = rom_spiflash_legacy_data;
            if pointer.is_null() {
                panic!("the ROM's flash description is missing: not started by the IDF bootloader");
            }
            *pointer
        };
        assert!(
            info.device_id != 0 && info.device_id != u32::MAX,
            "the ROM's flash description is empty: no chip was detected"
        );
        assert_eq!(
            info.sector_size, SECTOR_BYTES,
            "this driver assumes {SECTOR_BYTES} byte sectors, the chip reports {}",
            info.sector_size
        );
        Self { spi, info }
    }

    /// What the bootloader detected.
    #[inline]
    pub fn info(&self) -> Info {
        self.info
    }

    /// The chip's size in bytes.
    #[inline]
    pub fn size_bytes(&self) -> u32 {
        self.info.chip_size
    }

    /// Returns the PAC peripheral.
    #[inline]
    pub fn release(self) -> SPI1 {
        self.spi
    }

    /// Reads `buffer.len()` bytes from `offset`.
    pub fn read(&self, offset: u32, buffer: &mut [u8]) {
        self.check(offset, buffer.len() as u32);
        let mut staging = Staging([0; BURST_BYTES]);
        for (index, chunk) in buffer.chunks_mut(BURST_BYTES).enumerate() {
            let address = offset + (index * BURST_BYTES) as u32;
            let code = rom_read(address, &mut staging, chunk.len());
            assert_eq!(code, 0, "the flash did not read at {address:#08x}");
            chunk.copy_from_slice(&staging.0[..chunk.len()]);
        }
    }

    /// Erases the 4 KiB sector containing `offset`.
    pub fn erase_sector(&self, offset: u32) {
        assert!(offset < MAX_OFFSET, "the ROM cannot address past 16 MiB");
        let sector = offset / SECTOR_BYTES;
        let code = rom_erase(sector, &self.info);
        assert_eq!(code, 0, "the flash did not erase sector {sector}");
    }

    /// Programs `data` at `offset`, without erasing first.
    ///
    /// Flash can only clear bits, so the range must already be erased.
    pub fn write(&self, offset: u32, data: &[u8]) {
        self.check(offset, data.len() as u32);
        // A ragged tail is programmed a whole word at a time, so the rounding has
        // to fit as well: at the top of the 16 MiB window it would otherwise
        // program bytes at offset zero.
        assert!(
            (offset + data.len() as u32).next_multiple_of(4) <= MAX_OFFSET,
            "the last word of the write would pass 16 MiB"
        );
        let mut staging = Staging([0; BURST_BYTES]);
        let mut written = 0;
        while written < data.len() {
            let take = core::cmp::min(data.len() - written, BURST_BYTES);
            staging.0[..take].copy_from_slice(&data[written..written + take]);
            // A ragged tail is padded with `0xFF`, which leaves the bits
            // underneath untouched.
            for byte in &mut staging.0[take..] {
                *byte = 0xFF;
            }
            let address = offset + written as u32;
            let code = rom_write(address, &staging, take, &self.info);
            assert_eq!(code, 0, "the flash did not program at {address:#08x}");
            written += take;
        }
    }

    /// Rejects what the ROM cannot address, before anything is touched.
    fn check(&self, offset: u32, len: u32) {
        assert!(
            offset
                .checked_add(len)
                .is_some_and(|end| end <= MAX_OFFSET),
            "the ROM cannot address past 16 MiB"
        );
        assert!(
            offset.saturating_add(len) <= self.info.chip_size,
            "the range ends past the chip's {} bytes",
            self.info.chip_size
        );
    }
}

// ============================================================================
// Every ROM call below runs with the flash cache stopped
// ============================================================================

#[crate::ramfunc]
fn rom_read(address: u32, staging: &mut Staging, len: usize) -> i32 {
    let state = unsafe { cache::suspend() };
    // SAFETY: `Staging` is four-byte aligned, and rounding the length up to a
    // whole word only reads bytes the caller asked for once the tail is trimmed.
    let code = unsafe {
        esp_rom_spiflash_read(
            address,
            staging.0.as_mut_ptr().cast::<u32>(),
            len.next_multiple_of(4) as i32,
        )
    };
    // SAFETY: this function runs from RAM, so the fetch that follows is safe.
    unsafe { cache::resume(state) };
    code
}

#[crate::ramfunc]
fn rom_erase(sector: u32, chip: &Info) -> i32 {
    let state = unsafe { cache::suspend() };
    // SAFETY: the sector number came from an offset below 16 MiB, the chip
    // description is the ROM's own (in RAM), and the cache is off throughout.
    let code = unsafe {
        let code = esp_rom_spiflash_erase_sector(sector);
        if code == 0 {
            esp_rom_spiflash_wait_idle(chip);
        }
        code
    };
    // SAFETY: as above.
    unsafe { cache::resume(state) };
    code
}

#[crate::ramfunc]
fn rom_write(address: u32, staging: &Staging, len: usize, chip: &Info) -> i32 {
    let state = unsafe { cache::suspend() };
    // SAFETY: `Staging` is four-byte aligned and the rounded length stays inside
    // it; the chip description is in RAM.
    let code = unsafe {
        let code = esp_rom_spiflash_write(
            address,
            staging.0.as_ptr().cast::<u32>(),
            len.next_multiple_of(4) as i32,
        );
        if code == 0 {
            esp_rom_spiflash_wait_idle(chip);
        }
        code
    };
    // SAFETY: as above.
    unsafe { cache::resume(state) };
    code
}
