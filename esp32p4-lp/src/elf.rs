//! Minimal ELF32 reader for LP images.
//!
//! The HP core can copy an LP image straight out of the ELF the LP crate was
//! linked into: every `SHF_ALLOC`, non-`SHT_NOBITS` section carries its own
//! load address and bytes, and `.bss` is handled by zeroing LP SRAM before the
//! copy. That keeps the build free of `objcopy`-style flattening.

use crate::abi::{LP_IMAGE_BASE, LP_SHARED_ADDR};

const SHT_NOBITS: u32 = 8;
const SHF_ALLOC: u32 = 0x2;
const ELF_HEADER_SIZE: usize = 52;
const SECTION_HEADER_SIZE: usize = 40;
/// An LP image has a handful of sections; this is far above what the linker
/// produces and keeps the reader allocator-free.
const MAX_SECTIONS: usize = 32;

/// Why an ELF was rejected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ElfError {
    /// Not a 32-bit little-endian ELF file.
    NotElf,
    /// A header or section runs past the end of the buffer.
    Truncated,
    /// A section loads outside the LP image window.
    OutsideImage,
    /// The file carries no loadable sections.
    NoSections,
    /// More than [`MAX_SECTIONS`] loadable sections.
    TooManySections,
}

/// Visit each loadable section as `(load address, bytes)`, in address order.
///
/// The caller copies the bytes; this only validates them against the LP image
/// window.
pub fn for_each_section(elf: &[u8], mut visit: impl FnMut(u32, &[u8])) -> Result<(), ElfError> {
    if elf.len() < ELF_HEADER_SIZE || &elf[0..4] != b"\x7fELF" {
        return Err(ElfError::NotElf);
    }
    if elf[4] != 1 || elf[5] != 1 {
        // 32-bit, little-endian.
        return Err(ElfError::NotElf);
    }

    let shoff = u32_at(elf, 32)? as usize;
    let shentsize = u16_at(elf, 46)? as usize;
    let shnum = u16_at(elf, 48)? as usize;
    if shentsize < SECTION_HEADER_SIZE {
        return Err(ElfError::NotElf);
    }

    let mut sections = [(0u32, 0usize, 0usize); MAX_SECTIONS];
    let mut count = 0;
    for index in 0..shnum {
        let header = shoff + index * shentsize;
        let sh_type = u32_at(elf, header + 4)?;
        let sh_flags = u32_at(elf, header + 8)?;
        let sh_addr = u32_at(elf, header + 12)?;
        let sh_offset = u32_at(elf, header + 16)? as usize;
        let sh_size = u32_at(elf, header + 20)? as usize;

        if sh_flags & SHF_ALLOC == 0 || sh_type == SHT_NOBITS || sh_size == 0 {
            continue;
        }
        let end = sh_offset.checked_add(sh_size).ok_or(ElfError::Truncated)?;
        if end > elf.len() {
            return Err(ElfError::Truncated);
        }
        if !within_image(sh_addr, sh_size) {
            return Err(ElfError::OutsideImage);
        }
        if count == MAX_SECTIONS {
            return Err(ElfError::TooManySections);
        }
        sections[count] = (sh_addr, sh_offset, sh_size);
        count += 1;
    }

    if count == 0 {
        return Err(ElfError::NoSections);
    }

    let sections = &mut sections[..count];
    insertion_sort(sections);

    for &(addr, offset, size) in sections.iter() {
        visit(addr, &elf[offset..offset + size]);
    }
    Ok(())
}

fn insertion_sort(sections: &mut [(u32, usize, usize)]) {
    for index in 1..sections.len() {
        let mut current = index;
        while current > 0 && sections[current].0 < sections[current - 1].0 {
            sections.swap(current, current - 1);
            current -= 1;
        }
    }
}

fn within_image(addr: u32, size: usize) -> bool {
    let start = addr as usize;
    match start.checked_add(size) {
        Some(end) => start >= LP_IMAGE_BASE && end <= LP_SHARED_ADDR,
        None => false,
    }
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16, ElfError> {
    let bytes = data.get(offset..offset + 2).ok_or(ElfError::Truncated)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32, ElfError> {
    let bytes = data.get(offset..offset + 4).ok_or(ElfError::Truncated)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
