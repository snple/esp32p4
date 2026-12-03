//! Reading, erasing and programming the flash chip.
//!
//! This is a port of ESP-IDF's flash stack, with the same division of labour:
//!
//! | Layer | ESP-IDF | here |
//! |-------|---------|------|
//! | request slicing, bounds, cache handling | `esp_flash_api.c` | [`Flash::read`] / [`Flash::write`] / [`Flash::erase_region`] |
//! | chip semantics (write enable, page program, erase, status polling) | `spi_flash_chip_generic.c` | the `_locked` helpers at the bottom |
//! | one command on the wire | `spi_flash_hal_common_command` in `spi_flash_hal_common.inc` | [`command`] |
//! | pads, clock, chip detection | `esp_flash_spi_init.c` | [`Flash::init`] |
//!
//! The 2nd-stage bootloader leaves the MSPI controller configured and the flash
//! mapped at `0x4000_0000`, so code and constants need none of this; what needs it
//! is everything that has to *drive the chip*.
//!
//! ```ignore
//! let flash = Flash::init(dp.SPI1);
//! flash.erase_sector(0x100_000);
//! flash.write(0x100_000, b"...")?;
//! let mut back = [0u8; 16];
//! flash.read(0x100_000, &mut back);
//! ```
//!
//! # The one register that matters
//!
//! `SPI_MEM_CTRL` resets with `fdummy_rin` and `fdummy_wout` set, and those bits
//! tell the controller to *drive the bus* during the dummy and data phases of a
//! transfer. With them left on, no data phase ever moved a byte: a user-mode
//! read-id returned `f5 d5 75` instead of `c8 40 19` at every clock divider and
//! sampling edge, page program programmed nothing, and `FLASH_READ` left the
//! buffer untouched. Every command below therefore runs with `SPI_MEM_CTRL =
//! WP only`, which is the state ESP-IDF's
//! `bootloader_flash_execute_command_common` puts the controller in (`ctrl.val =
//! 0` plus WP high); measured, that turns `f5 d5 75` into `c8 40 19`. The saved
//! value is restored afterwards, so the controller is left as the bootloader had
//! it.
//!
//! # Reads and writes on one line
//!
//! The read mode stays single line (`0x03`). Quad and dual variants are a speed
//! feature and need the chip's QE bit negotiated through the status register;
//! ESP-IDF's `set_io_mode` does that, this driver does not.
//!
//! # Crossing 16 MiB
//!
//! The short opcodes (`0x03` read, `0x02` page program, `0x20` sector erase,
//! `0xD8` block erase) carry a 24-bit address, so on their own they reach only the
//! first 16 MiB of this 32 MiB part. The chip also answers four-byte variants —
//! `0x13`, `0x12`, `0x21`, `0xDC` — which take 32 bits, and every operation here
//! picks the variant that fits: `opcode_for` switches as soon as a burst would end
//! past the boundary, so a read that straddles 16 MiB works too. On P4 revision 1
//! and later the address-phase width also has to be announced in
//! `SPI_MEM_CACHE_FCTRL.SPI_MEM_CACHE_USR_ADDR_4BYTE`; `command` sets and clears it
//! from the requested width, which is what ESP-IDF's
//! `spimem_flash_ll_set_addr_bitlen` does.
//!
//! Measured on the part fitted here: the host's `11 12 … 20` at `0x1FFF000` reads
//! back byte for byte, a 32-byte burst from `0xFFFFF0` returns the tail of the low
//! half followed by the host's `aa bb cc dd` at `0x1000000`, and 300 bytes written
//! at `0x1EE0000` came back identical when the host dumped them.
//!
//! # What still stops at 16 MiB
//!
//! An **application image** cannot cross the boundary: the 2nd-stage bootloader
//! reads segment headers through the ROM's `esp_rom_spiflash_read`, which truncates
//! the address to 24 bits — measured, asking it for `0x1FFF000` returns the bytes
//! of `0xFFF000`. The same 24-bit phase explains why `espflash` refuses an app
//! partition larger than 16 MB. So the ceiling that remains is about images, not
//! about this driver's reach.
//!
//! The CPU's **cache window** is the other place: mapping an MMU entry at physical
//! page `0x1FF` and reading through it returns page `0xFF`'s bytes, i.e. the
//! cache's own flash reads are three-byte addressed. Do not confuse that with the
//! four-byte *opcodes* used here; they bypass the cache, which is why every
//! operation below suspends it.
//!
//! Finally, the chip's sticky **four-byte address mode** (`0xB7`) is not the way
//! in: sending it and failing to leave it leaves the bootloader unable to read its
//! own image until the board is power-cycled, because the bootloader still sends
//! three address bytes. The dedicated four-byte opcodes avoid that state entirely.
//!
//! # Running with the cache stopped
//!
//! The chip shares its pads with the cache, so every operation stops the L2 cache
//! ([`cache::suspend`]) and runs from RAM (`#[ramfunc]`), like ESP-IDF's
//! `spi_flash_disable_interrupts_caches_and_other_cpu`. Data is staged through a
//! stack buffer, so a caller may pass `include_bytes!` data or any slice that
//! itself lives in flash.
//!
//! # What is not here
//!
//! - **No partition table**: offsets and bytes only.
//! - **No write-protection handling beyond [`Flash::unlock`]**, which clears the
//!   status register's block-protect bits (called by [`Flash::init`] only when
//!   they are set).
//! - **No suspend of an in-progress erase**, no OTA, no encryption, no vendor
//!   specific quirks beyond the density mapping.

use esp32p4_pac::{SPI1, spi1};

use crate::cache;

/// Bytes in an erase sector on every chip this driver supports.
pub const SECTOR_BYTES: u32 = 4 * 1024;

/// Bytes in a page program, the largest single program operation.
pub const PAGE_BYTES: u32 = 256;

/// Bytes in a block erase.
pub const BLOCK_BYTES: u32 = 64 * 1024;

/// Largest offset the 24-bit commands can address.
pub const MAX_OFFSET: u32 = 16 * 1024 * 1024;

/// Bytes per wire transfer: the `W0..W15` buffer.
const BURST_BYTES: usize = 64;

/// Status-register bit: the chip is busy.
const STATUS_WIP: u8 = 1 << 0;
/// Status-register bits: block protection (bits 2-5).
const STATUS_BLOCK_PROTECT: u8 = 0x3C;

// Opcodes, as in ESP-IDF's `spi_flash_defs.h`.
const CMD_RDID: u16 = 0x9f;
/// The same operations with a 32-bit address, as in
/// `spi_flash_chip_generic.c`'s `*_4B` commands.
const CMD_READ_4B: u16 = 0x13;
const CMD_PROGRAM_PAGE_4B: u16 = 0x12;
const CMD_SECTOR_ERASE_4B: u16 = 0x21;
const CMD_BLOCK_ERASE_4B: u16 = 0xdc;
const CMD_RDSR: u16 = 0x05;
const CMD_WRSR: u16 = 0x01;
const CMD_WREN: u16 = 0x06;
const CMD_WRDI: u16 = 0x04;
const CMD_READ: u16 = 0x03;
const CMD_PROGRAM_PAGE: u16 = 0x02;
const CMD_SECTOR_ERASE: u16 = 0x20;
const CMD_BLOCK_ERASE: u16 = 0xd8;
const CMD_CHIP_ERASE: u16 = 0xc7;

/// Polls a status register may take before the chip is declared stuck.
///
/// An iteration is one whole read-status command, so a sector erase's tens of
/// milliseconds fits many times over; the bound only catches "this will never
/// finish".
const POLL_LIMIT: u32 = 2_000_000;

/// What the chip reported about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Info {
    /// JEDEC identification: manufacturer in bits 23..16, type in 15..8,
    /// capacity in 7..0.
    pub device_id: u32,
    /// Size in bytes, decoded from the capacity byte.
    pub size_bytes: u32,
    /// Page program size.
    pub page_bytes: u32,
    /// Sector erase size.
    pub sector_bytes: u32,
    /// Block erase size.
    pub block_bytes: u32,
}

/// A stack buffer the controller can read and write four bytes at a time.
#[repr(align(4))]
struct Staging([u8; BURST_BYTES]);

/// The flash chip.
pub struct Flash {
    spi: SPI1,
    info: Info,
}

impl Flash {
    /// Detects the chip and brings the controller into a known state.
    ///
    /// Follows `esp_flash_init_main` / `memspi_host_init_pointers`: the pads and
    /// clock are the bootloader's (they belong to the cache too), the chip is
    /// identified with a read-id, its size is decoded from the capacity byte, and
    /// block protection is cleared if the status register has any.
    pub fn init(spi: SPI1) -> Self {
        let mut flash = Self {
            spi,
            info: Info {
                device_id: 0,
                size_bytes: 0,
                page_bytes: PAGE_BYTES,
                sector_bytes: SECTOR_BYTES,
                block_bytes: BLOCK_BYTES,
            },
        };

        let mut staging = Staging([0; BURST_BYTES]);
        let id = read_id(flash.regs(), &mut staging);
        assert!(
            id != 0 && id != u32::MAX,
            "no flash answered the read-id command (got {id:#010x})"
        );

        // As in `spi_flash_chip_generic_detect_size`: the capacity byte is a
        // binary exponent, with 0x1A-0x1F standing for the linear 0x20-0x25
        // range that some vendors print in the datasheet instead.
        let mut density = id & 0xff;
        if density > 0x19 {
            density -= 6;
        }
        assert!(
            (0x10..=0x22).contains(&density),
            "unsupported capacity byte {:#04x} in id {id:#010x}",
            id & 0xff
        );

        flash.info.device_id = id;
        flash.info.size_bytes = 1 << density;

        if flash.status() & STATUS_BLOCK_PROTECT != 0 {
            flash.unlock();
        }

        flash
    }

    /// What the chip reported about itself.
    #[inline]
    pub fn info(&self) -> Info {
        self.info
    }

    /// The chip's size in bytes.
    #[inline]
    pub fn size_bytes(&self) -> u32 {
        self.info.size_bytes
    }

    /// The register block, for callers that need to look at the controller.
    #[inline]
    pub fn regs(&self) -> &spi1::RegisterBlock {
        &self.spi
    }

    /// Returns the PAC peripheral.
    #[inline]
    pub fn release(self) -> SPI1 {
        self.spi
    }

    /// Status register 1.
    pub fn status(&self) -> u8 {
        let mut staging = Staging([0; BURST_BYTES]);
        read_status(self.regs(), &mut staging)
    }

    /// Whether the chip is still busy with an erase or a program.
    pub fn busy(&self) -> bool {
        self.status() & STATUS_WIP != 0
    }

    /// Clears the status register's block-protect bits, so writes and erases are
    /// accepted.
    ///
    /// Writing status registers is what `bootloader_flash_unlock` does on every
    /// boot; this follows the same shape — write enable, then status register 1
    /// with the protection bits cleared, then wait for the chip.
    pub fn unlock(&self) {
        let mut staging = Staging([0; BURST_BYTES]);
        write_status(self.regs(), &mut staging, 0x00);
    }

    /// Reads `buffer.len()` bytes from `offset`.
    pub fn read(&self, offset: u32, buffer: &mut [u8]) {
        self.check(offset, buffer.len() as u32);
        let mut staging = Staging([0; BURST_BYTES]);
        for (index, chunk) in buffer.chunks_mut(BURST_BYTES).enumerate() {
            let address = offset + (index * BURST_BYTES) as u32;
            let ok = read_bytes(self.regs(), address, &mut staging, chunk.len());
            assert!(ok, "the flash did not finish reading at {address:#08x}");
            chunk.copy_from_slice(&staging.0[..chunk.len()]);
        }
    }

    /// Erases the 4 KiB sector containing `offset`.
    pub fn erase_sector(&self, offset: u32) {
        self.check(offset, SECTOR_BYTES);
        let address = offset & !(SECTOR_BYTES - 1);
        let mut staging = Staging([0; BURST_BYTES]);
        assert!(
            erase(self.regs(), address, &mut staging, false),
            "the flash did not erase the sector at {address:#08x}"
        );
    }

    /// Erases `len` bytes starting at `offset`, using block erases where it can.
    ///
    /// `offset` and `len` must be whole sectors.
    pub fn erase_region(&self, offset: u32, len: u32) {
        assert_eq!(
            offset % SECTOR_BYTES,
            0,
            "an erase region must start on a sector boundary"
        );
        assert_eq!(
            len % SECTOR_BYTES,
            0,
            "an erase region must be whole sectors"
        );
        self.check(offset, len);

        let mut staging = Staging([0; BURST_BYTES]);
        let mut address = offset;
        let end = offset + len;
        while address < end {
            // A block erase covers 64 KiB when the region allows it, which is
            // 16 sectors in one command.
            let block = address.is_multiple_of(BLOCK_BYTES) && address + BLOCK_BYTES <= end;
            assert!(
                erase(self.regs(), address, &mut staging, block),
                "the flash did not erase at {address:#08x}"
            );
            address += if block { BLOCK_BYTES } else { SECTOR_BYTES };
        }
    }

    /// Erases the whole chip.
    pub fn erase_chip(&self) {
        let mut staging = Staging([0; BURST_BYTES]);
        assert!(
            erase_chip(self.regs(), &mut staging),
            "the flash did not erase the chip"
        );
    }

    /// Programs `data` at `offset`, without erasing first.
    ///
    /// Flash can only clear bits, so the range must already be erased. The data
    /// is split at page boundaries, and each page is preceded by a write enable —
    /// the same shape as `spi_flash_chip_generic_write`.
    pub fn write(&self, offset: u32, data: &[u8]) {
        self.check(offset, data.len() as u32);
        let mut staging = Staging([0; BURST_BYTES]);
        let mut written = 0;
        while written < data.len() {
            let address = offset + written as u32;
            // A page program may not cross a page boundary, and one transfer
            // carries at most `BURST_BYTES`.
            let page_left = (PAGE_BYTES - address % PAGE_BYTES) as usize;
            let take = core::cmp::min(data.len() - written, core::cmp::min(page_left, BURST_BYTES));
            staging.0[..take].copy_from_slice(&data[written..written + take]);
            let ok = program_page(self.regs(), address, &mut staging, take);
            assert!(ok, "the flash did not program at {address:#08x}");
            written += take;
        }
    }

    /// Rejects what the chip cannot hold and what the 24-bit commands cannot
    /// address, before anything is touched.
    fn check(&self, offset: u32, len: u32) {
        assert!(
            offset.checked_add(len).is_some_and(|end| end <= self.info.size_bytes),
            "the range ends past the chip's {} bytes",
            self.info.size_bytes
        );
    }

}

// ============================================================================
// Chip semantics; every one of these runs with the flash cache stopped
// ============================================================================

/// Reads the identification and puts it in the order the datasheets print.
///
/// The chip answers manufacturer, type, capacity; the returned value has them in
/// bits 23..16, 15..8 and 7..0, which is what `memspi_host_read_id_hs` does with
/// the same three bytes.
#[crate::ramfunc]
fn read_id(regs: &spi1::RegisterBlock, staging: &mut Staging) -> u32 {
    // Three bytes only: some chips keep clocking out manufacturer bytes after
    // that, and a fourth byte would land where the capacity sits.
    let ok = command(regs, CMD_RDID, 0, 0, 0, staging, 0, 3);
    assert!(ok, "the read-id command did not finish");
    let raw = u32::from(staging.0[0])
        | u32::from(staging.0[1]) << 8
        | u32::from(staging.0[2]) << 16;
    let manufacturer = raw & 0xff;
    let rest = (raw >> 16) | (raw & 0xff00);
    (manufacturer << 16) | rest
}

#[crate::ramfunc]
fn read_status(regs: &spi1::RegisterBlock, staging: &mut Staging) -> u8 {
    let ok = command(regs, CMD_RDSR, 0, 0, 0, staging, 0, 1);
    assert!(ok, "the read-status command did not finish");
    staging.0[0]
}

#[crate::ramfunc]
fn write_status(regs: &spi1::RegisterBlock, staging: &mut Staging, value: u8) {
    staging.0[0] = value;
    assert!(
        command(regs, CMD_WREN, 0, 0, 0, staging, 0, 0),
        "the write-enable command did not finish"
    );
    assert!(
        command(regs, CMD_WRSR, 0, 0, 0, staging, 1, 0),
        "the write-status command did not finish"
    );
    wait_ready(regs);
    assert!(
        command(regs, CMD_WRDI, 0, 0, 0, staging, 0, 0),
        "the write-disable command did not finish"
    );
}

/// Polls status register 1 until the write-in-progress bit clears.
#[crate::ramfunc]
fn wait_ready(regs: &spi1::RegisterBlock) -> bool {
    let mut staging = Staging([0; BURST_BYTES]);
    let mut spins = 0u32;
    loop {
        if !command(regs, CMD_RDSR, 0, 0, 0, &mut staging, 0, 1) {
            return false;
        }
        if staging.0[0] & STATUS_WIP == 0 {
            return true;
        }
        if spins == POLL_LIMIT {
            return false;
        }
        spins += 1;
    }
}

#[crate::ramfunc]
fn read_bytes(
    regs: &spi1::RegisterBlock,
    address: u32,
    staging: &mut Staging,
    len: usize,
) -> bool {
    let (opcode, bits) = opcode_for(CMD_READ, CMD_READ_4B, address, len as u32);
    command(regs, opcode, address, bits, 0, staging, 0, len)
}

/// Which opcode and address width to use for a range.
///
/// A burst that starts below 16 MiB and ends above it has to take the four-byte
/// form too, otherwise the chip wraps the address it was only given three bytes
/// of.
#[crate::ramfunc]
fn opcode_for(near: u16, far: u16, address: u32, len: u32) -> (u16, u32) {
    match address.checked_add(len) {
        Some(end) if end as usize <= MAX_OFFSET as usize => (near, 24),
        _ => (far, 32),
    }
}

/// Erases a sector or a block, with the write enable ESP-IDF sends first.
#[crate::ramfunc]
fn erase(regs: &spi1::RegisterBlock, address: u32, staging: &mut Staging, block: bool) -> bool {
    let (near, far) = if block {
        (CMD_BLOCK_ERASE, CMD_BLOCK_ERASE_4B)
    } else {
        (CMD_SECTOR_ERASE, CMD_SECTOR_ERASE_4B)
    };
    let (opcode, bits) = opcode_for(near, far, address, if block { BLOCK_BYTES } else { SECTOR_BYTES });
    command(regs, CMD_WREN, 0, 0, 0, staging, 0, 0)
        && command(regs, opcode, address, bits, 0, staging, 0, 0)
        && wait_ready(regs)
}

#[crate::ramfunc]
fn erase_chip(regs: &spi1::RegisterBlock, staging: &mut Staging) -> bool {
    command(regs, CMD_WREN, 0, 0, 0, staging, 0, 0)
        && command(regs, CMD_CHIP_ERASE, 0, 0, 0, staging, 0, 0)
        && wait_ready(regs)
}

#[crate::ramfunc]
fn program_page(
    regs: &spi1::RegisterBlock,
    address: u32,
    staging: &mut Staging,
    len: usize,
) -> bool {
    // The page program needs the write enable, and both go out back to back so no
    // other transaction can slip in between.
    let (opcode, bits) = opcode_for(CMD_PROGRAM_PAGE, CMD_PROGRAM_PAGE_4B, address, len as u32);
    let state = unsafe { cache::suspend() };
    let ok = command(regs, CMD_WREN, 0, 0, 0, &mut Staging([0; BURST_BYTES]), 0, 0)
        && command(regs, opcode, address, bits, 0, staging, len, 0)
        && wait_ready(regs);
    // SAFETY: this function runs from RAM, so the fetch that follows is safe.
    unsafe { cache::resume(state) };
    ok
}

// ============================================================================
// One command on the wire: the `spi_flash_hal_common_command` equivalent
// ============================================================================

/// Drives one user-mode transaction and returns whether it finished.
///
/// `mosi` and `miso` are the number of bytes to send and receive through the
/// staging buffer; `address_bits` and `dummy` shape the address and dummy phases,
/// exactly like ESP-IDF's `common_command`.
///
/// `SPI_MEM_CTRL` is set to write-protect-high and nothing else for the duration,
/// then restored: leaving `fdummy_rin`/`fdummy_wout` at their reset value keeps
/// the controller driving the bus through the data phases, and then no data moves
/// at all (see the module documentation).
// Eight plain arguments rather than a struct: this runs with the cache stopped,
// so it must not read a descriptor out of flash.
#[allow(clippy::too_many_arguments)]
#[crate::ramfunc]
fn command(
    regs: &spi1::RegisterBlock,
    opcode: u16,
    address: u32,
    address_bits: u32,
    dummy: u32,
    staging: &mut Staging,
    mosi: usize,
    miso: usize,
) -> bool {
    if mosi > BURST_BYTES || miso > BURST_BYTES {
        return false;
    }

    let old_ctrl = regs.spi_mem_ctrl.read_val().bits();
    let old_user = regs.spi_mem_user.read_bits();
    let old_user1 = regs.spi_mem_user1.read_bits();
    let old_user2 = regs.spi_mem_user2.read_bits();

    // WP stays high; everything the reset value sets in `fdummy_*` has to go.
    regs.spi_mem_ctrl.write_bits(SPI_MEM_CTRL_WP);

    regs.spi_mem_user.write_bits(0);
    regs.spi_mem_user
        .set_spi_mem_usr_command();
    regs.spi_mem_user2.write_spi_mem_usr_command_bitlen(7);
    regs.spi_mem_user2
        .write_spi_mem_usr_command_value(u32::from(opcode));

    if address_bits > 0 {
        regs.spi_mem_addr.write_bits(address);
        regs.spi_mem_user1
            .write_spi_mem_usr_addr_bitlen(address_bits - 1);
        // On P4 revision 1 and later the flash path needs telling that the
        // address phase is four bytes; ESP-IDF's
        // `spimem_flash_ll_set_addr_bitlen` flips the same bit.
        if address_bits == 32 {
            regs.spi_mem_cache_fctrl
                .set_spi_mem_cache_usr_addr_4byte();
        } else {
            regs.spi_mem_cache_fctrl
                .clr_spi_mem_cache_usr_addr_4byte();
        }
        regs.spi_mem_user.set_spi_mem_usr_addr();
    }
    if dummy > 0 {
        regs.spi_mem_user1
            .write_spi_mem_usr_dummy_cyclelen(dummy - 1);
        regs.spi_mem_user.set_spi_mem_usr_dummy();
    }

    if mosi > 0 {
        regs.spi_mem_mosi_dlen
            .write_spi_mem_usr_mosi_dbitlen(((mosi as u32) * 8) - 1);
        regs.spi_mem_user.set_spi_mem_usr_mosi();
        copy_in(regs, staging, mosi);
    } else {
        regs.spi_mem_mosi_dlen.write_bits(0);
    }
    if miso > 0 {
        regs.spi_mem_miso_dlen
            .write_spi_mem_usr_miso_dbitlen(((miso as u32) * 8) - 1);
        regs.spi_mem_user.set_spi_mem_usr_miso();
    } else {
        regs.spi_mem_miso_dlen.write_bits(0);
    }

    regs.spi_mem_cmd.write_bits(spi1::SpiMemCmd::SPI_MEM_USR);

    let mut spins = 0u32;
    let ok = loop {
        if regs.spi_mem_cmd.read_bits() & spi1::SpiMemCmd::SPI_MEM_USR == 0
            && regs.spi_mem_cmd.spi_mem_mst_st() == 0
        {
            break true;
        }
        if spins == POLL_LIMIT {
            break false;
        }
        spins += 1;
    };

    if miso > 0 {
        copy_out(regs, staging, miso);
    }

    regs.spi_mem_ctrl.write_bits(old_ctrl);
    regs.spi_mem_user.write_bits(old_user);
    regs.spi_mem_user1.write_bits(old_user1);
    regs.spi_mem_user2.write_bits(old_user2);

    ok
}

/// Write-protect high, everything else clear. See [`command`].
const SPI_MEM_CTRL_WP: u32 = 1 << 21;

/// Copies `len` bytes into the `W0..W15` buffer, four at a time.
///
/// Raw pointers rather than indexing: a bounds check here would be a call into
/// the panic handler, which lives in flash.
#[crate::ramfunc]
fn copy_in(regs: &spi1::RegisterBlock, staging: &Staging, len: usize) {
    let words = core::ptr::addr_of!(regs.spi_mem_w0) as *const u32;
    let source = staging.0.as_ptr();
    let mut index = 0;
    while index < len {
        let mut word = 0u32;
        let mut byte = 0;
        while byte < 4 && index + byte < len {
            // SAFETY: `index + byte < len <= BURST_BYTES`.
            word |= u32::from(unsafe { *source.add(index + byte) }) << (8 * byte);
            byte += 1;
        }
        // SAFETY: the block holds 16 words; the loop writes at most 16.
        unsafe { core::ptr::write_volatile(words.add(index / 4) as *mut u32, word) };
        index += 4;
    }
}

/// Copies `len` bytes back out of the `W0..W15` buffer.
#[crate::ramfunc]
fn copy_out(regs: &spi1::RegisterBlock, staging: &mut Staging, len: usize) {
    let words = core::ptr::addr_of!(regs.spi_mem_w0) as *const u32;
    let sink = staging.0.as_mut_ptr();
    let mut index = 0;
    while index < len {
        // SAFETY: as above.
        let word = unsafe { core::ptr::read_volatile(words.add(index / 4)) };
        let mut byte = 0;
        while byte < 4 && index + byte < len {
            // SAFETY: `index + byte < len <= BURST_BYTES`.
            unsafe { *sink.add(index + byte) = (word >> (8 * byte)) as u8 };
            byte += 1;
        }
        index += 4;
    }
}
