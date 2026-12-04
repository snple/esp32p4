//! Build the image the mask ROM loads from flash `0x2000`.
//!
//! The ROM reads one image and jumps to it: a 24-byte header, then an 8-byte
//! header and the bytes of every segment, a checksum byte that has to be the
//! last byte of a 16-byte block, and - when the header says so - the SHA-256 of
//! everything that came before it. `esptool elf2image` writes this format; the
//! steps below are the same ones, so a bare-metal binary can be built with
//! cargo alone.
//!
//! Only RAM segments are produced. `esp32p4-boot` has none in the flash window -
//! mapping flash segments is what it exists to do - and `elf2image`'s handling
//! of them (padding so each one sits at the start of an MMU page, moving
//! `.flash.appdesc` to the front) is not implemented here: a segment that lands
//! in the flash window is rejected instead.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};

/// Bytes of the image header.
const HEADER_BYTES: usize = 24;
/// `esp_image_header_t.magic`.
const IMAGE_MAGIC: u8 = 0xE9;
/// The ROM XORs every segment byte into a checksum that starts at this value.
const CHECKSUM_SEED: u8 = 0xEF;
/// The checksum byte ends a 16-byte block, so the digest starts on one.
const CHECKSUM_BLOCK: usize = 16;
/// Segment data is written in whole words.
const SEGMENT_ALIGN: usize = 4;
/// `--flash-mode dio`.
const FLASH_MODE_DIO: u8 = 2;
/// `--flash-size 32MB` (`5`) and `--flash-freq 40m` (`0`), one nibble each.
const FLASH_SIZE_FREQ: u8 = 0x50;
/// `IMAGE_CHIP_ID` of the ESP32-P4.
const CHIP_ID: u16 = 18;
/// `WP_PIN_DISABLED`: the ROM skips flash-pin remapping when it reads this.
const WP_PIN_DISABLED: u8 = 0xEE;
/// `esp_image_header_t.segment_count` is one byte, and the ROM handles no more.
const MAX_SEGMENTS: usize = 16;

/// The P4's `MEMORY_MAP`, as esptool has it. Two adjacent segments only merge
/// when the list of regions they start in is the same - which is what keeps a
/// DRAM section from being folded into an IRAM one.
const MEMORY_MAP: &[(u32, u32, &str)] = &[
    (0x0000_0000, 0x0001_0000, "PADDING"),
    (0x4000_0000, 0x4C00_0000, "DROM"),
    (0x4FF0_0000, 0x4FFA_0000, "DRAM"),
    (0x4FF0_0000, 0x4FFA_0000, "BYTE_ACCESSIBLE"),
    (0x4FC0_0000, 0x4FC2_0000, "DROM_MASK"),
    (0x4FC0_0000, 0x4FC2_0000, "IROM_MASK"),
    (0x4000_0000, 0x4C00_0000, "IROM"),
    (0x4FF0_0000, 0x4FFA_0000, "IRAM"),
    (0x5010_8000, 0x5011_0000, "RTC_IRAM"),
    (0x5010_8000, 0x5011_0000, "RTC_DRAM"),
    (0x600F_E000, 0x6010_0000, "MEM_INTERNAL2"),
];

/// ELF section types whose contents end up in the image: the four that hold
/// bytes. `.bss` is `SHT_NOBITS` and is left out - the program clears it itself.
const SECTION_TYPES: [u32; 4] = [1, 14, 15, 16];

/// Where an address lives, as the list of overlapping regions.
fn memory_type(addr: u32) -> Vec<&'static str> {
    MEMORY_MAP
        .iter()
        .filter(|(start, end, _)| (*start..*end).contains(&addr))
        .map(|(_, _, name)| *name)
        .collect()
}

/// Whether an address is served from the flash window rather than from RAM.
fn is_flash_addr(addr: u32) -> bool {
    memory_type(addr)
        .iter()
        .any(|region| matches!(*region, "DROM" | "IROM" | "DROM_MASK" | "IROM_MASK"))
}

/// One loadable section of the ELF.
struct Section {
    name: String,
    addr: u32,
    data: Vec<u8>,
}

/// A segment as it will be written: an address and its bytes.
struct Segment {
    addr: u32,
    data: Vec<u8>,
}

/// Reads `elf`, writes the image next to it (or to `output`), and returns the path.
pub fn build(elf: &Path, output: Option<PathBuf>) -> Result<PathBuf> {
    let image = read_elf(elf)?;
    let output = output.unwrap_or_else(|| elf.with_extension("bin"));

    let segments = collect_segments(&image.sections)?;
    let image_bytes = write_image(image.entry, &segments);

    fs::write(&output, &image_bytes)
        .with_context(|| format!("Failed to write {}", output.display()))?;

    println!(
        "{}: {} segments, {} bytes -> {}",
        elf.display(),
        segments.len(),
        image_bytes.len(),
        output.display()
    );
    Ok(output)
}

/// The parts of an ELF this tool needs.
struct Image {
    entry: u32,
    sections: Vec<Section>,
}

fn read_elf(path: &Path) -> Result<Image> {
    let data = fs::read(path).with_context(|| format!("Failed to read {}", path.display()))?;
    ensure!(
        data.len() >= 52,
        "{} is too short to be an ELF header",
        path.display()
    );
    ensure!(
        data[0..4] == [0x7F, b'E', b'L', b'F'],
        "{} is not an ELF file",
        path.display()
    );
    ensure!(
        data[4] == 1 && data[5] == 1,
        "{} is not a little-endian 32-bit ELF",
        path.display()
    );
    // EM_RISCV; the mask ROM of this part only ever runs RISC-V code.
    ensure!(
        u16_at(&data, 18)? == 0xF3,
        "{} is not a RISC-V ELF",
        path.display()
    );

    let entry = u32_at(&data, 24)?;
    let section_table = u32_at(&data, 32)? as usize;
    let section_entry_bytes = u16_at(&data, 46)? as usize;
    let section_count = u16_at(&data, 48)? as usize;
    let names_index = u16_at(&data, 50)? as usize;
    ensure!(
        section_entry_bytes == 40 && section_count > 0 && names_index < section_count,
        "{} has an unexpected section table",
        path.display()
    );

    let header = |index: usize| -> Result<[u32; 10]> {
        let base = section_table + index * section_entry_bytes;
        let mut fields = [0u32; 10];
        for (field, value) in fields.iter_mut().enumerate() {
            *value = u32_at(&data, base + field * 4)
                .with_context(|| format!("section header {index} is truncated"))?;
        }
        Ok(fields)
    };

    let names = header(names_index)?;
    let names = &data[names[4] as usize..][..names[5] as usize];

    let mut sections = Vec::new();
    for index in 0..section_count {
        // sh_name, sh_type, sh_flags, sh_addr, sh_offset, sh_size, ...
        let [name_offset, kind, _flags, addr, offset, size, ..] = header(index)?;

        if !SECTION_TYPES.contains(&kind) || addr == 0 || size == 0 {
            continue;
        }

        let start = offset as usize;
        let end = start + size as usize;
        ensure!(
            end <= data.len(),
            "section {index} runs past the end of the file"
        );

        let mut contents = data[start..end].to_vec();
        // The ROM takes a segment length in whole words, and esptool pads each
        // one before it merges anything.
        let aligned = contents.len().next_multiple_of(SEGMENT_ALIGN);
        contents.resize(aligned, 0);

        sections.push(Section {
            name: name_of(names, name_offset as usize),
            addr,
            data: contents,
        });
    }

    Ok(Image { entry, sections })
}

/// Resolves a section name through the section-name string table.
fn name_of(table: &[u8], offset: usize) -> String {
    let rest = &table[offset.min(table.len())..];
    let end = rest
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(rest.len());
    String::from_utf8_lossy(&rest[..end]).into_owned()
}

/// Folds contiguous sections into segments, the way `elf2image` does.
///
/// Merging happens in section-header order, not address order: a linker script
/// that emits `.text` before `.rodata` leaves them as two segments even when
/// they are adjacent in memory.
fn collect_segments(sections: &[Section]) -> Result<Vec<Segment>> {
    for section in sections {
        if is_flash_addr(section.addr) {
            bail!(
                "section {} is at {:#010x}, in the flash window, which this tool does \
                 not lay out; esp32p4-boot runs from RAM, so use esptool elf2image if \
                 flash segments are really wanted",
                section.name,
                section.addr
            );
        }
    }

    let mut segments: Vec<Segment> = Vec::new();
    for section in sections {
        let continues = segments.last().is_some_and(|previous| {
            previous.addr + previous.data.len() as u32 == section.addr
                && memory_type(previous.addr) == memory_type(section.addr)
        });
        if continues {
            let previous = segments.last_mut().expect("checked above");
            previous.data.extend_from_slice(&section.data);
        } else {
            segments.push(Segment {
                addr: section.addr,
                data: section.data.clone(),
            });
        }
    }

    segments.sort_by_key(|segment| segment.addr);

    ensure!(
        segments.len() <= MAX_SEGMENTS,
        "{} segments, but the image header has room for {MAX_SEGMENTS}",
        segments.len()
    );

    Ok(segments)
}

/// Lays out the header, the segments, the checksum and the digest.
fn write_image(entry: u32, segments: &[Segment]) -> Vec<u8> {
    let mut image = Vec::new();

    image.extend_from_slice(&[
        IMAGE_MAGIC,
        segments.len() as u8,
        FLASH_MODE_DIO,
        FLASH_SIZE_FREQ,
    ]);
    image.extend_from_slice(&entry.to_le_bytes());
    image.push(WP_PIN_DISABLED);
    // SPI pin drive strengths: the reset value for every pin, packed two to a byte.
    image.extend_from_slice(&[0, 0, 0]);
    image.extend_from_slice(&CHIP_ID.to_le_bytes());
    image.push(0); // min_chip_rev, the legacy field
    image.extend_from_slice(&0u16.to_le_bytes()); // min_chip_rev_full
    image.extend_from_slice(&u16::MAX.to_le_bytes()); // max_chip_rev_full
    image.extend_from_slice(&[0; 4]); // reserved
    image.push(1); // hash_appended
    debug_assert_eq!(image.len(), HEADER_BYTES);

    let mut checksum = CHECKSUM_SEED;
    for segment in segments {
        // Then an 8-byte header per segment: load address, then the length.
        image.extend_from_slice(&segment.addr.to_le_bytes());
        image.extend_from_slice(&(segment.data.len() as u32).to_le_bytes());
        image.extend_from_slice(&segment.data);
        for &byte in &segment.data {
            checksum ^= byte;
        }
    }

    // The checksum is the last byte of a 16-byte block, so the digest that
    // follows it starts on a 16-byte boundary - which is where the ROM and
    // ESP-IDF's verifier look for it.
    let padding = (CHECKSUM_BLOCK - 1) - image.len() % CHECKSUM_BLOCK;
    image.resize(image.len() + padding, 0);
    image.push(checksum);

    let digest = Sha256::digest(&image);
    image.extend_from_slice(&digest);
    image
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16> {
    let bytes = data.get(offset..offset + 2).context("truncated ELF")?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32> {
    let bytes = data.get(offset..offset + 4).context("truncated ELF")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(addr: u32, len: usize) -> Segment {
        Segment {
            addr,
            data: vec![0xAA; len],
        }
    }

    #[test]
    fn the_checksum_is_the_last_byte_of_a_sixteen_byte_block() {
        let image = write_image(0x4FFA_E400, &[segment(0x4FFA_DFC0, 0x2A4)]);

        let checksum_at = image.len() - 32 - 1;
        assert_eq!((checksum_at + 1) % 16, 0);
    }

    #[test]
    fn the_digest_covers_the_checksum() {
        let image = write_image(0x4FFA_E400, &[segment(0x4FFA_DFC0, 0x2A4)]);

        let (body, digest) = image.split_at(image.len() - 32);
        assert_eq!(Sha256::digest(body).as_slice(), digest);
    }

    #[test]
    fn contiguous_sections_become_one_segment() {
        let sections = vec![
            Section {
                name: ".first".into(),
                addr: 0x4FF0_0000,
                data: vec![1; 4],
            },
            Section {
                name: ".second".into(),
                addr: 0x4FF0_0004,
                data: vec![2; 4],
            },
        ];

        let segments = collect_segments(&sections).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].data, [1, 1, 1, 1, 2, 2, 2, 2]);
    }

    #[test]
    fn a_gap_keeps_two_segments() {
        let sections = vec![
            Section {
                name: ".first".into(),
                addr: 0x4FF0_0000,
                data: vec![1; 4],
            },
            Section {
                name: ".second".into(),
                addr: 0x4FF0_0008,
                data: vec![2; 4],
            },
        ];

        assert_eq!(collect_segments(&sections).unwrap().len(), 2);
    }

    #[test]
    fn flash_segments_are_rejected() {
        let sections = vec![Section {
            name: ".text".into(),
            addr: 0x4000_0020,
            data: vec![0; 4],
        }];

        let error = collect_segments(&sections)
            .err()
            .expect("flash segment accepted");
        assert!(error.to_string().contains("flash window"), "{error}");
    }
}
