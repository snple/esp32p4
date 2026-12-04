//! Second-stage bootloader for the ESP32-P4, in Rust.
//!
//! The mask ROM reads the image at flash `0x2000` into RAM and jumps to it. What
//! runs here then does the work ESP-IDF's `bootloader` does:
//!
//! 1. silence the watchdogs the ROM arms for the boot
//! 2. raise the clock tree and size the caches the way an application expects
//! 3. read the partition table at `0x8000` and pick an application partition
//! 4. verify the image's SHA-256 against the digest appended to it
//! 5. map the image's flash segments into the cache window and copy its RAM
//!    segments to where they belong
//! 6. hand over to the application's `_start`
//!
//! Early logging goes through the ROM's `ets_printf`: the console the ROM already
//! owns is the only one guaranteed to work before the clock tree and the USB
//! Serial/JTAG peripheral are set up. If any step fails, the bootloader stays here
//! and keeps talking, which is the state the host needs to reflash the board.
//!
//! # Status
//!
//! Measured on the board (v3.2 die): the ROM loads this image, the clock tree ends
//! at 100 MHz from the 400 MHz CPLL with the 480 MHz SPLL running, the L2 cache is
//! the 128 KB the application's `memory.x` assumes, the partition table parses,
//! `factory` is chosen, the SHA-256 matches, the segments are mapped and copied,
//! and the applications (the flash test and a USB Serial/JTAG heartbeat) run from
//! the hand-over.
//!
//! Keep the ESP-IDF bootloader at `0x2000` reachable until a Rust one is known
//! good on the board:
//!
//! ```text
//! espflash read-flash 0x2000 0x6000 idf_bootloader.bin   # keep a copy first
//! espflash write-bin 0x2000 idf_bootloader.bin           # put it back
//! ```
//!
//! # Building the image
//!
//! The image carries no app descriptor, so `espflash save-image` refuses it;
//! `esptool` builds it. Give it the same flash mode, size and frequency as the
//! ESP-IDF bootloader's header: the ROM configures the flash and the cache from
//! that header, and this bootloader leaves both alone.
//!
//! ```text
//! cargo build -p esp32p4-boot --target riscv32imafc-unknown-none-elf --release
//! esptool --chip esp32p4 elf2image --flash-mode dio --flash-freq 40m \
//!     --flash-size 32MB -o boot.bin \
//!     target/riscv32imafc-unknown-none-elf/release/esp32p4-boot
//! espflash write-bin 0x2000 boot.bin
//! ```

#![no_std]
#![no_main]

use core::ffi::c_char;
use core::mem::transmute;

use esp32p4_hal::clock::{ClockTree, Pll, RootSource, SocDividers};
use esp32p4_hal::flash::Flash;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::regi2c;
use esp32p4_hal::sha::{Hash, Hasher, Sha};

// The ROM's `printf`. Writes to whichever console the ROM brought up.
unsafe extern "C" {
    fn ets_printf(format: *const c_char, ...) -> i32;
}

/// Where the partition table lives and how big it can be.
const PARTITION_TABLE_OFFSET: u32 = 0x8000;
const PARTITION_TABLE_BYTES: usize = 0xC00;
/// Partition table entry magic, little-endian `0x50AA`.
const PARTITION_MAGIC: u16 = 0x50AA;

/// `esp_image_header_t.magic`.
const IMAGE_MAGIC: u8 = 0xE9;
/// Bytes of the image header, then of each segment header.
const IMAGE_HEADER_BYTES: u32 = 24;
const SEGMENT_HEADER_BYTES: u32 = 8;

/// The cache window the bootloader maps the image into.
const FLASH_WINDOW: u32 = 0x4000_0000;
const FLASH_WINDOW_END: u32 = 0x4400_0000;
/// MMU page size, and the `SPI_MMU_ITEM_CONTENT` valid bit.
const MMU_PAGE: u32 = 0x10000;
const MMU_VALID: u32 = 1 << 12;
const MMU_PAGE_MASK: u32 = 0x7ff;

/// Bytes per flash read while hashing and copying.
const CHUNK: usize = 4096;

/// Cache line size, for aligning an invalidate range.
const CACHE_LINE: u32 = 64;
/// `CACHE_MAP_*` from the ROM's `cache.h`.
const CACHE_MAP_ALL: u32 = 0x3F;
/// `CACHE_SIZE_128K`, `CACHE_LINE_SIZE_64B`, and the way count ESP-IDF's
/// `cache_hal_init_l2_cache` passes.
const CACHE_SIZE_128K: u32 = 9;
const CACHE_LINE_64B: u32 = 3;
const CACHE_WAYS: u32 = 8;

// The ROM's cache API, the same calls ESP-IDF makes.
unsafe extern "C" {
    fn Cache_Set_L2_Cache_Mode(size: u32, ways: u32, line_size: u32);
    fn Cache_Invalidate_Addr(map: u32, addr: u32, size: u32) -> i32;
    fn Cache_Disable_L2_Cache() -> u32;
    fn Cache_Enable_L2_Cache(autoload: u32);
    fn Cache_Enable_L1_CORE0_ICache(autoload: u32);
    fn Cache_Enable_L1_DCache(autoload: u32);
}

/// Prints a message, taking at most 95 bytes of it.
fn log(message: &[u8]) {
    // The ROM's `printf` walks a C string, so a slice that is not NUL-terminated
    // - the partition label, for one - would run into whatever follows it.
    let mut buffer = [0u8; 96];
    let len = message.len().min(buffer.len() - 1);
    buffer[..len].copy_from_slice(&message[..len]);
    // SAFETY: the buffer is NUL-terminated and lives on this stack, in RAM.
    unsafe { ets_printf(c"%s".as_ptr(), buffer.as_ptr().cast::<c_char>()) };
    // Give the console time to drain: the jump to the application re-enumerates
    // the USB-Serial/JTAG device and whatever is still queued is lost.
    esp32p4_hal::delay::delay_us(2_000);
}

/// Prints `label` followed by `value` in hex.
///
/// Formats into a local buffer rather than handing the ROM a `%s` and a `%x`:
/// the ROM's `printf` walks a C string, so a label that is not NUL-terminated
/// would run into whatever follows it in memory.
fn log_hex(label: &[u8], value: u32) {
    let mut buffer = [0u8; 96];
    let mut len = 0;
    for &byte in label.iter().take(buffer.len() - 10) {
        buffer[len] = byte;
        len += 1;
    }
    for shift in (0..8).rev() {
        let digit = ((value >> (shift * 4)) & 0xf) as u8;
        buffer[len] = if digit < 10 {
            b'0' + digit
        } else {
            b'a' + digit - 10
        };
        len += 1;
    }
    buffer[len] = b'\n';
    len += 1;
    buffer[len] = 0;
    // SAFETY: the buffer is NUL-terminated and lives on this stack, in RAM.
    unsafe { ets_printf(c"%s".as_ptr(), buffer.as_ptr().cast::<c_char>()) };
    esp32p4_hal::delay::delay_us(2_000);
}

/// Write-protect unlock key for the LP and TIMG watchdogs.
const WDT_UNLOCK_KEY: u32 = 0x50D8_3AA1;

/// Silences the watchdogs the ROM arms for its own flash boot.
///
/// The RTC watchdog and timer group 0/1's watchdog come out of reset with "flash
/// boot protection" enabled, and the hardware keeps them running from that bit
/// alone: the application clearing `WDT_EN` is not enough. The registers are
/// write-protected, so the key goes in first - without it every write here is
/// silently dropped and the chip resets about 0.6 s into the application.
/// ESP-IDF's `bootloader_config_wdt` clears the same bits the same way.
fn silence_watchdogs() {
    let dp = unsafe { Peripherals::steal() };
    dp.TIMG0.wdtwprotect.write_wdt_wkey(WDT_UNLOCK_KEY);
    dp.TIMG0.wdtconfig0.clr_wdt_flashboot_mod_en();
    dp.TIMG0.wdtconfig0.clr_wdt_en();
    dp.TIMG0.wdtwprotect.write_wdt_wkey(0);

    dp.TIMG1.wdtwprotect.write_wdt_wkey(WDT_UNLOCK_KEY);
    dp.TIMG1.wdtconfig0.clr_wdt_flashboot_mod_en();
    dp.TIMG1.wdtconfig0.clr_wdt_en();
    dp.TIMG1.wdtwprotect.write_wdt_wkey(0);

    let rwdt = &dp.LP_WDT;
    rwdt.wprotect.write_wdt_wkey(WDT_UNLOCK_KEY);
    rwdt.config0.clr_wdt_flashboot_mod_en();
    rwdt.config0.clr_wdt_en();
    rwdt.wprotect.write_wdt_wkey(0);

    // The super watchdog keeps counting after the RTC one is off, and nothing
    // feeds it in a bare-metal program: ESP-IDF's `bootloader_super_wdt_auto_feed`
    // turns on the hardware feed, which the application is not expected to do.
    rwdt.swd_wprotect.write_swd_wkey(WDT_UNLOCK_KEY);
    rwdt.swd_config.set_swd_auto_feed_en();
    rwdt.swd_wprotect.write_swd_wkey(0);
}

/// Brings up the clock tree the way ESP-IDF's second-stage bootloader leaves it.
///
/// The ROM runs the core at 40 MHz from the crystal with every PLL off, so an
/// application that takes a PLL-derived reference clock — the UART's `PLL_F80M`,
/// the USB PHY's 48 MHz — gets nothing and prints garbage. ESP-IDF's
/// `bootloader_clock_configure` raises the CPU to 100 MHz from the 400 MHz CPLL
/// and starts the SPLL in the process; this does the same through the HAL's
/// clock tree, which also handles the analog calibration the ROM API needs.
fn configure_clocks(clocks: &ClockTree) {
    // A reset does not clear the always-on clock tree, so a warm start can find
    // `ROOT_CLK` already muxed to the CPLL - where the PLL cannot be retuned.
    // Fall back to the crystal first, with the divider chain a pass-through.
    // SAFETY: nothing is running off the CPLL's calibration while it is only
    // being muxed away from; the dividers below are programmed right after.
    unsafe {
        clocks.set_root_source(RootSource::Xtal);
        clocks.set_dividers(SocDividers {
            cpu: 1,
            mem: 1,
            sys: 1,
            apb: 1,
        });
    }

    regi2c::init();
    // SAFETY: nothing is running off either PLL any more – `ROOT_CLK` is the
    // crystal and no peripheral has selected a PLL-derived reference clock – so
    // stopping them for the retune disturbs nothing.
    unsafe {
        clocks.set_pll_frequency(Pll::Cpll, 400);
        clocks.set_pll_frequency(Pll::Spll, 480);
        // 100 MHz is the boot rate ESP-IDF leaves: the top step of this PLL
        // needs `MEM_CLK` at 200 MHz or below, so the CPU divider is four.
        clocks.set_cpu_frequency(100);
    }
}

/// Sets the L2 cache size and turns it on, as `bootloader_init_ext_mem` does.
///
/// L2MEM and the L2 cache share the same 768 KB, so the size decides where the
/// application's RAM starts: `esp32p4-examples/memory.x` assumes the 128 KB ESP-IDF
/// carves off the bottom (`0x4FF0_0000`..`0x4FF2_0000`). Whatever the ROM left
/// enabled — its own cache for reading the boot image — is invalidated here.
fn configure_cache() {
    // SAFETY: only cache configuration; this code runs from RAM.
    unsafe {
        Cache_Enable_L2_Cache(0);
        Cache_Set_L2_Cache_Mode(CACHE_SIZE_128K, CACHE_WAYS, CACHE_LINE_64B);
        Cache_Invalidate_Addr(CACHE_MAP_ALL, FLASH_WINDOW, FLASH_WINDOW_END - FLASH_WINDOW);
        // The ROM leaves the L1 caches in whatever state its own boot flow
        // needed; an application executing from flash needs both of them on.
        Cache_Enable_L1_CORE0_ICache(0);
        Cache_Enable_L1_DCache(0);
    }
}

/// Drops every cached line for the pages a segment will occupy.
///
/// The window still holds lines from the previous program or from the ROM's own
/// mapping, and after the MMU entries change those lines would be handed out for
/// the wrong physical pages.
fn invalidate_window(load: u32, len: u32) {
    let start = load & !(MMU_PAGE - 1);
    let size = (load - start + len).next_multiple_of(CACHE_LINE);
    // SAFETY: cache maintenance only.
    unsafe { Cache_Invalidate_Addr(CACHE_MAP_ALL, start, size) };
}

/// One entry of the partition table.
#[derive(Clone, Copy)]
struct Partition {
    kind: u8,
    subtype: u8,
    offset: u32,
    size: u32,
    label: [u8; 16],
}

/// Reads the partition table and picks the application to boot.
///
/// `factory` wins; failing that the first OTA slot. Anything else is skipped,
/// which is what the bootloader in ESP-IDF does when it has no OTA data.
fn find_app(table: &[u8]) -> Option<Partition> {
    let mut ota = None;
    let mut index = 0;
    while (index + 1) * 32 <= table.len() {
        let entry = &table[index * 32..index * 32 + 32];
        index += 1;

        let magic = u16::from_le_bytes([entry[0], entry[1]]);
        if magic != PARTITION_MAGIC {
            // The md5 entry and the erased tail of the table end it.
            continue;
        }

        let mut label = [0u8; 16];
        label.copy_from_slice(&entry[12..28]);
        let partition = Partition {
            kind: entry[2],
            subtype: entry[3],
            offset: u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]),
            size: u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]),
            label,
        };

        // Application partitions: type 0, subtype 0 for factory and 0x10.. for OTA.
        if partition.kind == 0 && partition.subtype == 0 {
            return Some(partition);
        }
        if partition.kind == 0 && partition.subtype == 0x10 && ota.is_none() {
            ota = Some(partition);
        }
    }
    ota
}

/// A segment of the application image, as it sits in flash.
#[derive(Clone, Copy)]
struct Segment {
    /// Offset of the segment's data, relative to the start of the image.
    data: u32,
    /// Where the bootloader puts it: RAM, or the flash window for XIP segments.
    load: u32,
    len: u32,
}

/// Walks the segment headers and returns where each segment lives.
///
/// Fails on a header whose magic does not match, which is what a blank or
/// half-written partition looks like.
fn segments_of(flash: &Flash, image: u32, out: &mut [Segment; 16]) -> Option<(usize, u32, u8)> {
    let mut header = [0u8; IMAGE_HEADER_BYTES as usize];
    flash.read(image, &mut header);
    if header[0] != IMAGE_MAGIC {
        return None;
    }
    let count = header[1] as usize;
    if count == 0 || count > out.len() {
        return None;
    }

    let mut offset = IMAGE_HEADER_BYTES;
    for slot in out.iter_mut().take(count) {
        let mut segment = [0u8; SEGMENT_HEADER_BYTES as usize];
        flash.read(image + offset, &mut segment);
        let load = u32::from_le_bytes([segment[0], segment[1], segment[2], segment[3]]);
        let len = u32::from_le_bytes([segment[4], segment[5], segment[6], segment[7]]);
        *slot = Segment {
            data: offset + SEGMENT_HEADER_BYTES,
            load,
            len,
        };
        offset += SEGMENT_HEADER_BYTES + len;
    }
    Some((count, offset, header[23]))
}

/// Checks the image's SHA-256 against the digest appended to it.
fn verify(flash: &Flash, sha: &Sha, image: u32, end: u32, segments: usize) -> bool {
    // The digest covers the image up to the end of its checksum bytes, rounded up
    // to 16 bytes; the digest itself follows.
    let padded = (end + segments as u32).next_multiple_of(16);

    let mut hasher = Hasher::new(sha, Hash::Sha256);
    let mut buffer = [0u8; CHUNK];
    let mut offset = 0;
    while offset < padded {
        let take = core::cmp::min(CHUNK as u32, padded - offset) as usize;
        flash.read(image + offset, &mut buffer[..take]);
        hasher.update(&buffer[..take]);
        offset += take as u32;
    }

    let mut stored = [0u8; 32];
    flash.read(image + padded, &mut stored);
    let mut computed = [0u8; esp32p4_hal::sha::MAX_DIGEST_BYTES];
    let computed = hasher.finish(&mut computed);

    computed == stored
}

/// Points MMU entries at the flash pages backing a segment, so the application
/// can execute and read it from the cache window.
///
/// The mapping starts at the entry the segment's virtual address falls in, which
/// for an application loaded at the bottom of the window is entry 0 — the same
/// layout ESP-IDF's `bootloader_mmap` produces.
fn map_segment(flash_offset: u32, load: u32, len: u32) -> bool {
    let in_page = flash_offset % MMU_PAGE;
    // The segment's virtual address has to sit at the same offset inside its page
    // as its flash address does, or the image was linked for a different layout.
    if load % MMU_PAGE != in_page || !(FLASH_WINDOW..FLASH_WINDOW_END).contains(&load) {
        return false;
    }

    let first_entry = (load - in_page - FLASH_WINDOW) / MMU_PAGE;
    let first_page = flash_offset / MMU_PAGE;
    let pages = (in_page + len).div_ceil(MMU_PAGE);

    let mmu = unsafe { Peripherals::steal() }.SPI0;
    for page in 0..pages {
        let entry = first_entry + page;
        mmu.spi_mem_mmu_item_index.write_spi_mmu_item_index(entry);
        mmu.spi_mem_mmu_item_content
            .write_bits(((first_page + page) & MMU_PAGE_MASK) | MMU_VALID);
    }
    true
}

/// Marks every flash MMU entry invalid, as ESP-IDF's `mmu_hal_unmap_all` does
/// before installing the application's mapping.
fn unmap_all() {
    let mmu = unsafe { Peripherals::steal() }.SPI0;
    for entry in 0..1024 {
        mmu.spi_mem_mmu_item_index.write_spi_mmu_item_index(entry);
        mmu.spi_mem_mmu_item_content.write_bits(0);
    }
}

/// Copies a RAM segment to where the application expects it.
fn copy_segment(flash: &Flash, image: u32, segment: &Segment) -> bool {
    if segment.load + segment.len > 0x4ffc_0000 {
        return false;
    }
    let mut buffer = [0u8; CHUNK];
    let mut copied = 0;
    while copied < segment.len {
        let take = core::cmp::min(CHUNK as u32, segment.len - copied) as usize;
        flash.read(image + segment.data + copied, &mut buffer[..take]);
        // SAFETY: the destination is the application's RAM, checked above, and
        // the bootloader itself lives above it.
        unsafe {
            core::ptr::copy_nonoverlapping(
                buffer.as_ptr(),
                (segment.load + copied) as *mut u8,
                take,
            );
        }
        copied += take as u32;
    }
    true
}

#[main]
fn main() -> ! {
    silence_watchdogs();
    log(b"\nesp32p4-boot: second stage, in Rust\n\0");

    let dp = unsafe { Peripherals::steal() };
    let clocks = ClockTree::init(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST);
    configure_clocks(&clocks);
    log_hex(b"  cpu: ", clocks.cpu_hz() / 1_000_000);
    log_hex(b"  cpll: ", clocks.pll_hz(Pll::Cpll) / 1_000_000);
    log_hex(b"  spll: ", clocks.pll_hz(Pll::Spll) / 1_000_000);
    let (hp, _lp) = clocks.release();

    configure_cache();

    let flash = Flash::init(dp.SPI1);
    log_hex(b"  flash size: ", flash.size_bytes());

    let mut table = [0u8; PARTITION_TABLE_BYTES];
    flash.read(PARTITION_TABLE_OFFSET, &mut table);
    let Some(app) = find_app(&table) else {
        log(b"  no application partition in the table\n\0");
        halt();
    };
    log(b"  partition: ");
    log(&app.label);
    log_hex(b"\n  at: ", app.offset);
    log_hex(b"  size: ", app.size);

    let mut segments = [Segment {
        data: 0,
        load: 0,
        len: 0,
    }; 16];
    let Some((count, end, has_digest)) = segments_of(&flash, app.offset, &mut segments) else {
        log(b"  the image header is not valid\n\0");
        halt();
    };
    log_hex(b"  segments: ", count as u32);
    log_hex(b"  image bytes: ", end);

    let sha = Sha::init(dp.SHA, &hp);
    if has_digest != 0 {
        if !verify(&flash, &sha, app.offset, end, count) {
            log(b"  the image's sha256 does not match\n\0");
            halt();
        }
        log(b"  sha256: ok\n\0");
    } else {
        log(b"  no digest appended, skipping verification\n\0");
    }

    let mut header = [0u8; IMAGE_HEADER_BYTES as usize];
    flash.read(app.offset, &mut header);
    let entry = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);

    for (index, segment) in segments[..count].iter().enumerate() {
        if segment.load >= FLASH_WINDOW && segment.load < FLASH_WINDOW_END {
            continue;
        }
        if !copy_segment(&flash, app.offset, segment) {
            log_hex(b"  cannot copy segment ", index as u32);
            halt();
        }
        log_hex(b"  copied segment ", index as u32);
    }

    // The segments are in place, so install the mapping. As in ESP-IDF's
    // `set_cache_and_start_app`, the external-memory cache is stopped while the
    // MMU entries change, and the lines of the old mapping are dropped first.
    for segment in &segments[..count] {
        if segment.load >= FLASH_WINDOW && segment.load < FLASH_WINDOW_END {
            invalidate_window(segment.load, segment.len);
        }
    }
    let autoload = unsafe { Cache_Disable_L2_Cache() };
    unmap_all();
    for (index, segment) in segments[..count].iter().enumerate() {
        if segment.load >= FLASH_WINDOW && segment.load < FLASH_WINDOW_END {
            if !map_segment(app.offset + segment.data, segment.load, segment.len) {
                log_hex(b"  cannot map segment ", index as u32);
                halt();
            }
            log_hex(b"  mapped segment ", index as u32);
        }
    }
    // SAFETY: the mapping is complete and this code runs from RAM.
    unsafe { Cache_Enable_L2_Cache(autoload) };

    log_hex(b"  starting the application at ", entry);

    // SAFETY: the image was verified, its segments are in place, and interrupts
    // are masked by `_start`, which the entry point points at.
    unsafe {
        let start: extern "C" fn() -> ! = transmute(entry);
        start()
    }
}

/// Parks the core, still talking, so the host can reflash the board.
fn halt() -> ! {
    log(b"  halted: reflash the board, or reset to try again\n\0");
    loop {
        core::hint::spin_loop();
    }
}
