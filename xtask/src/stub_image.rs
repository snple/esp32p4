//! `cargo xtask stub-image`: assemble the deep-sleep wake stub and keep the
//! byte array in `esp32p4-hal/src/wake_stub.rs` in step with the listing.
//!
//! The image runs from LP SRAM before the boot, so it cannot be built by the
//! HAL itself: a library has no build script that may cross-compile assembly for
//! the target, and the array has to be a plain `const` for the driver to copy.
//! The listing is therefore the source of truth and this command is what turns
//! it into bytes. It lives in the workspace root next to `esp32p4.yaml`, for the
//! same reason: both are inputs that produce checked-in code.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use object::{Object, ObjectSection};

/// Assembles `listing` and compares the result with the array in `source`.
pub fn run(listing: &Path, source: &Path, assembler: &str, write: bool) -> Result<()> {
    let image = assemble(listing, assembler)?;
    let text = std::fs::read_to_string(source)
        .with_context(|| format!("Failed to read {}", source.display()))?;
    let found = find_array(&text)?;

    if found.bytes == image {
        println!(
            "✓ {} matches the listing ({} bytes)",
            source.display(),
            image.len()
        );
        return Ok(());
    }

    // Report the first word that differs, which is where the listing and the
    // array stopped describing the same program.
    let common = found.bytes.len().min(image.len());
    let first = (0..common)
        .find(|&index| found.bytes[index] != image[index])
        .unwrap_or(common);
    let word = first & !3;
    let window = |bytes: &[u8]| -> String {
        bytes[word..(word + 4).min(bytes.len())]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    println!(
        "listing is {} bytes, the array is {} bytes",
        image.len(),
        found.bytes.len()
    );
    println!(
        "first difference at byte {first} (word {}): listing {}, array {}",
        word / 4,
        window(&image),
        window(&found.bytes)
    );

    if !write {
        bail!("the stub array is stale; rerun with --write to rebuild it");
    }

    let bytes = format_array(&image);
    let mut updated = String::with_capacity(text.len());
    updated.push_str(&text[..found.start]);
    updated.push_str(&bytes);
    updated.push_str(&text[found.end..]);

    std::fs::write(source, updated)
        .with_context(|| format!("Failed to write {}", source.display()))?;
    println!("✓ rewrote {} with {} bytes", source.display(), image.len());
    Ok(())
}

/// Runs the assembler on `listing` and returns the bytes of `.text`.
fn assemble(listing: &Path, assembler: &str) -> Result<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("esp32p4-stub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).context("Failed to create a temp dir")?;
    let object = tmp.join("stub.o");

    let output = Command::new(assembler)
        .args([
            "--target=riscv32-unknown-elf",
            "-march=rv32ima",
            "-mabi=ilp32",
            "-c",
        ])
        .arg(listing)
        .arg("-o")
        .arg(&object)
        .output()
        .with_context(|| format!("Failed to run `{assembler}`; it has to be on PATH"))?;

    if !output.status.success() {
        let _ = std::fs::remove_dir_all(&tmp);
        bail!(
            "`{assembler}` failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let elf = std::fs::read(&object).context("Failed to read the assembled object")?;
    let _ = std::fs::remove_dir_all(&tmp);

    let file = object::File::parse(&*elf).context("Failed to parse the assembled object")?;
    let text = file
        .section_by_name(".text")
        .context("the object has no .text section")?;
    Ok(text.data()?.to_vec())
}

/// Where the array payload lives inside the source, and what it holds.
struct Found {
    /// Byte offset of the first element, just past the `[`.
    start: usize,
    /// Byte offset just past the last element, at the `]`.
    end: usize,
    bytes: Vec<u8>,
}

/// Finds `const STUB: [u8; N] = [ ... ];` and reads the numbers in it.
fn find_array(text: &str) -> Result<Found> {
    const HEAD: &str = "const STUB: [u8; ";
    let head = text
        .find(HEAD)
        .context("the source has no `const STUB: [u8; N]`")?;
    let open = head + text[head..].find("= [").context("the array has no `= [`")? + 3;
    let close = open
        + text[open..]
            .find("];")
            .context("the array is not terminated by `];`")?;

    let payload = &text[open..close];
    let mut bytes = Vec::new();
    for token in payload.split(|c: char| c == ',' || c.is_whitespace()) {
        if token.is_empty() {
            continue;
        }
        let digits = token
            .strip_prefix("0x")
            .with_context(|| format!("`{token}` is not a hex byte"))?;
        bytes.push(
            u8::from_str_radix(digits, 16)
                .with_context(|| format!("`{token}` is not a hex byte"))?,
        );
    }

    Ok(Found {
        start: open,
        end: close,
        bytes,
    })
}

/// Formats the image the way the array is written: sixteen bytes per line.
fn format_array(image: &[u8]) -> String {
    let mut out = String::from("\n");
    for chunk in image.chunks(16) {
        out.push_str("    ");
        let line: Vec<String> = chunk.iter().map(|byte| format!("0x{byte:02x},")).collect();
        out.push_str(&line.join(" "));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_reformats_an_array() {
        let source = "const STUB: [u8; 2] = [\n    0x01, 0xab,\n];\n";
        let found = find_array(source).unwrap();
        assert_eq!(found.bytes, [1, 0xab]);
        assert_eq!(format_array(&found.bytes), "\n    0x01, 0xab,\n");
        // Writing it back over itself produces the same text.
        let mut rebuilt = String::new();
        rebuilt.push_str(&source[..found.start]);
        rebuilt.push_str(&format_array(&found.bytes));
        rebuilt.push_str(&source[found.end..]);
        assert_eq!(rebuilt, source);
    }
}
