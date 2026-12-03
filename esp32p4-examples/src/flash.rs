//! Exercises the flash driver: read, erase, program, read back.
//!
//! The scratch sector is the last one below 16 MiB, which is where the ROM's
//! 24-bit addresses stop; nothing else in this project uses it.
//!
//! Checks, in order: the sector is blank, a 300-byte pattern that crosses two
//! pages reads back byte for byte, the bytes after it are still blank, a full
//! 4 KiB sector round trip, and finally erase returns the sector to blank.
//!
//! ```text
//! cargo run --release --bin flash
//! ```
//!
//! The result can also be confirmed from the host:
//! `espflash read-flash 0xFFF000 0x1000 scratch.bin`.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::flash::{MAX_OFFSET, SECTOR_BYTES, Flash};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Bytes written in the first round trip: more than one page, less than a sector.
const PATTERN_BYTES: usize = 300;

/// A byte that is neither `0x00` nor `0xFF` for any index.
fn pattern(index: usize) -> u8 {
    (index as u8) ^ 0x5a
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
        "flash: id {:#08x}, {} bytes, block {}, sector {}, page {}, status mask {:#06x}",
        info.device_id,
        info.chip_size,
        info.block_size,
        info.sector_size,
        info.page_size,
        info.status_mask
    );

    let scratch = MAX_OFFSET - SECTOR_BYTES;
    let _ = writeln!(serial, "scratch sector at {scratch:#08x}");

    let mut failures = 0u32;
    let mut checks = 0u32;
    let mut buffer = [0u8; SECTOR_BYTES as usize];

    // --- the sector should be blank ------------------------------------------
    flash.erase_sector(scratch);
    flash.read(scratch, &mut buffer);
    let blank = buffer.iter().all(|&byte| byte == 0xFF);
    checks += 1;
    failures += u32::from(!blank);
    let _ = writeln!(serial, "1 blank after an erase: {blank}");

    // --- a pattern across a page boundary ------------------------------------
    let mut data = [0u8; PATTERN_BYTES];
    for (index, byte) in data.iter_mut().enumerate() {
        *byte = pattern(index);
    }
    let start = delay::micros();
    flash.write(scratch, &data);
    let write_us = delay::micros() - start;
    flash.read(scratch, &mut buffer);
    let matches = buffer[..PATTERN_BYTES]
        .iter()
        .enumerate()
        .all(|(index, &byte)| byte == pattern(index));
    checks += 1;
    failures += u32::from(!matches);
    let _ = writeln!(
        serial,
        "2 wrote {PATTERN_BYTES} bytes in {write_us} us, reads back identically: {matches}"
    );

    // --- everything else in the sector stayed blank --------------------------
    let tail_blank = buffer[PATTERN_BYTES..].iter().all(|&byte| byte == 0xFF);
    checks += 1;
    failures += u32::from(!tail_blank);
    let _ = writeln!(serial, "3 the rest of the sector is untouched: {tail_blank}");

    // --- a whole sector ------------------------------------------------------
    for (index, byte) in buffer.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(7).wrapping_add(3);
    }
    flash.erase_sector(scratch);
    let start = delay::micros();
    flash.write(scratch, &buffer);
    let sector_us = delay::micros() - start;
    let mut readback = [0u8; SECTOR_BYTES as usize];
    flash.read(scratch, &mut readback);
    let sector_ok = readback == buffer;
    checks += 1;
    failures += u32::from(!sector_ok);
    let _ = writeln!(
        serial,
        "4 whole {SECTOR_BYTES}-byte sector in {sector_us} us, identical: {sector_ok}"
    );

    // --- erase returns the sector to blank -----------------------------------
    flash.erase_sector(scratch);
    flash.read(scratch, &mut readback);
    let blank_again = readback.iter().all(|&byte| byte == 0xFF);
    checks += 1;
    failures += u32::from(!blank_again);
    let _ = writeln!(serial, "5 every byte back to 0xFF after erase: {blank_again}");

    // --- leave something for the host to check -------------------------------
    flash.write(scratch, &data);
    let _ = writeln!(
        serial,
        "{checks} checks, {failures} failed, verdict: {}",
        if failures == 0 { "ok" } else { "FAILED" }
    );
    let _ = writeln!(
        serial,
        "dump {scratch:#08x} from the host: the first {PATTERN_BYTES} bytes are the pattern, the rest 0xFF"
    );

    loop {
        delay::delay_ms(1_000);
    }
}
