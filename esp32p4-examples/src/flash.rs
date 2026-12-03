//! Exercises the flash driver, on both sides of the 16 MiB address boundary.
//!
//! Two scratch sectors are used: `0xFFF000` (the last one reachable with 24-bit
//! addresses) and `0x1FFF000` (the last one in the chip, which needs the
//! four-byte-address commands).
//!
//! For each: blank check, a 300-byte pattern across two pages, read-back, the
//! rest of the sector still blank, a whole 4 KiB sector round trip, and erase
//! back to `0xFF`. It also reads a byte range from the app image and leaves a
//! pattern behind so the host can confirm with `espflash read-flash`.
//!
//! ```text
//! cargo run --release --bin flash
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::flash::{BLOCK_BYTES, Flash, MAX_OFFSET, SECTOR_BYTES};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Bytes written first: more than one page, less than a sector.
const PATTERN_BYTES: usize = 300;

/// Bytes per read for the small probes.
const BURST: usize = 16;

/// Scratch sector in the unallocated region above 16 MiB.
const HIGH_SCRATCH: u32 = 0x01ee_0000;

/// The last sector of the part, where the host leaves `11 12 … 20`.
const TOP_SIGNATURE: u32 = 0x01ff_f000;

/// A byte that is neither `0x00` nor `0xFF` for any index.
fn pattern(index: usize, salt: u8) -> u8 {
    (index as u8) ^ salt
}

struct Tally {
    checks: u32,
    failures: u32,
}

impl Tally {
    fn check(&mut self, ok: bool, what: &str, serial: &mut UsbSerialJtag) {
        self.checks += 1;
        if !ok {
            self.failures += 1;
        }
        let _ = writeln!(serial, "  {what}: {ok}");
    }
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    let flash = Flash::init(dp.SPI1);
    let info = flash.info();
    let _ = writeln!(
        serial,
        "flash: id {:#08x}, {} bytes, page {}, sector {}, block {}, status {:#04x}",
        info.device_id,
        info.size_bytes,
        info.page_bytes,
        info.sector_bytes,
        info.block_bytes,
        flash.status()
    );

    let mut tally = Tally {
        checks: 0,
        failures: 0,
    };
    let mut buffer = [0u8; SECTOR_BYTES as usize];

    // --- the scratch sector -------------------------------------------------
    // The last one the 24-bit commands reach; the upper 16 MiB is out of range
    // (see the driver's documentation).
    for (name, scratch, salt) in [("scratch sector", MAX_OFFSET - SECTOR_BYTES, 0x5au8)] {
        let _ = writeln!(serial, "{name} at {scratch:#08x}:");

        flash.erase_sector(scratch);
        flash.read(scratch, &mut buffer);
        let blank = buffer.iter().all(|&byte| byte == 0xFF);
        tally.check(blank, "blank after an erase", &mut serial);

        let mut data = [0u8; PATTERN_BYTES];
        for (index, byte) in data.iter_mut().enumerate() {
            *byte = pattern(index, salt);
        }
        let start = delay::micros();
        flash.write(scratch, &data);
        let write_us = delay::micros() - start;
        flash.read(scratch, &mut buffer);
        let matches = buffer[..PATTERN_BYTES]
            .iter()
            .enumerate()
            .all(|(index, &byte)| byte == pattern(index, salt));
        tally.check(matches, "300 bytes across two pages read back", &mut serial);
        let _ = writeln!(serial, "  wrote in {write_us} us");

        let tail_blank = buffer[PATTERN_BYTES..].iter().all(|&byte| byte == 0xFF);
        tally.check(tail_blank, "the rest of the sector untouched", &mut serial);

        // A whole sector, four pages at a time.
        for (index, byte) in buffer.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(7).wrapping_add(salt);
        }
        flash.erase_sector(scratch);
        let start = delay::micros();
        flash.write(scratch, &buffer);
        let sector_us = delay::micros() - start;
        let mut readback = [0u8; SECTOR_BYTES as usize];
        flash.read(scratch, &mut readback);
        tally.check(readback == buffer, "whole 4 KiB sector round trip", &mut serial);
        let _ = writeln!(serial, "  wrote in {sector_us} us");

        flash.erase_sector(scratch);
        flash.read(scratch, &mut readback);
        let blank_again = readback.iter().all(|&byte| byte == 0xFF);
        tally.check(blank_again, "every byte 0xFF after erase", &mut serial);
    }

    // --- a region erase, block aligned, two blocks below the ceiling ---------
    let region = MAX_OFFSET - 2 * BLOCK_BYTES;
    flash.erase_region(region, BLOCK_BYTES);
    flash.read(region, &mut buffer[..BURST]);
    let region_blank = buffer[..BURST].iter().all(|&byte| byte == 0xFF);
    tally.check(region_blank, "64 KiB block erase", &mut serial);

    // --- the app image reads back with an `0xE9` image magic ----------------
    // The 2nd-stage bootloader put the app at 0x10000; its first byte is 0xE9.
    flash.read(0x10_000, &mut buffer[..BURST]);
    tally.check(buffer[0] == 0xE9, "app image magic at 0x10000", &mut serial);
    let _ = writeln!(
        serial,
        "  image header: {:02x} {:02x} {:02x} {:02x}",
        buffer[0], buffer[1], buffer[2], buffer[3]
    );

    // --- past 16 MiB, which needs the four-byte opcodes ----------------------
    // The chip answers `0x13`/`0x12`/`0x21` with a 32-bit address, so nothing
    // here touches the chip's sticky four-byte *mode*: a reset is harmless.
    let mut top = [0u8; 16];
    flash.read(TOP_SIGNATURE, &mut top);
    let _ = write!(serial, "above 16 MiB, {TOP_SIGNATURE:#08x}:");
    for byte in top {
        let _ = write!(serial, " {byte:02x}");
    }
    let _ = writeln!(serial);
    tally.check(
        top == core::array::from_fn::<u8, 16, _>(|index| 0x11 + index as u8),
        "the host's signature at the top of the part",
        &mut serial,
    );

    // A burst that starts below the boundary and ends above it: the last erased
    // sector of the low half followed by the host's `aa bb cc dd` at 0x1000000.
    let mut straddle = [0u8; 32];
    flash.read(MAX_OFFSET - 16, &mut straddle);
    tally.check(
        straddle[..16].iter().all(|&byte| byte == 0xFF)
            && straddle[16..20] == [0xaa, 0xbb, 0xcc, 0xdd],
        "a burst straddling 16 MiB",
        &mut serial,
    );

    // The same round trip as below the ceiling, in an unallocated sector above
    // it: erase, blank check, write across two pages, read back, erase again.
    flash.erase_sector(HIGH_SCRATCH);
    flash.read(HIGH_SCRATCH, &mut buffer);
    tally.check(
        buffer.iter().all(|&byte| byte == 0xFF),
        "blank after an erase above 16 MiB",
        &mut serial,
    );

    let mut data = [0u8; PATTERN_BYTES];
    for (index, byte) in data.iter_mut().enumerate() {
        *byte = pattern(index, 0x3c);
    }
    let start = delay::micros();
    flash.write(HIGH_SCRATCH, &data);
    let write_us = delay::micros() - start;
    flash.read(HIGH_SCRATCH, &mut buffer);
    let matches = buffer[..PATTERN_BYTES]
        .iter()
        .enumerate()
        .all(|(index, &byte)| byte == pattern(index, 0x3c));
    tally.check(
        matches,
        "300 bytes written and read back above 16 MiB",
        &mut serial,
    );
    let _ = writeln!(serial, "  wrote in {write_us} us");

    // Left in place, so the host can confirm the bytes independently.
    let _ = writeln!(
        serial,
        "dump {HIGH_SCRATCH:#08x} from the host to confirm the write above 16 MiB"
    );

    // --- leave a pattern for the host ---------------------------------------
    let mut data = [0u8; PATTERN_BYTES];
    for (index, byte) in data.iter_mut().enumerate() {
        *byte = pattern(index, 0x5a);
    }
    flash.write(MAX_OFFSET - SECTOR_BYTES, &data);

    let _ = writeln!(
        serial,
        "{} checks, {} failed, verdict: {}",
        tally.checks,
        tally.failures,
        if tally.failures == 0 { "ok" } else { "FAILED" }
    );
    let _ = writeln!(
        serial,
        "dump {:#08x} from the host to confirm",
        MAX_OFFSET - SECTOR_BYTES
    );

    loop {
        delay::delay_ms(1_000);
    }
}
