//! Build automation tasks for esp32p4
//!
//! Run with `cargo xtask <command>`
//!
//! Available commands:
//! - `gen-pac`: Generate PAC files from the YAML register map
//! - `svd-to-yaml`: Convert a CMSIS-SVD file into the YAML register map
//! - `stub-image`: Assemble the deep-sleep wake stub and check the bytes in
//!   `esp32p4-hal`

mod generator;
mod stub_image;
mod svd_parser;
mod types;
mod yaml;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(name = "xtask")]
#[command(about = "Build automation tasks for esp32p4")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate PAC files from the YAML register map
    GenPac {
        /// Path to the YAML register map (default: esp32p4.yaml in workspace root)
        #[arg(short, long)]
        yaml: Option<PathBuf>,

        /// Output directory (default: esp32p4-pac/src/generated)
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Skip compilation check after generation
        #[arg(long)]
        no_check: bool,

        /// Only verify that the checked-in generated code is up to date with
        /// the YAML register map. Generates to a temporary directory and
        /// compares; writes nothing.
        #[arg(long)]
        check: bool,
    },

    /// Convert a CMSIS-SVD file into the YAML register map
    ///
    /// The checked-in esp32p4.yaml is the source of truth; this is only needed
    /// when starting over from a vendor SVD. The vendor file is incomplete
    /// (EMAC, TIMG timer 1, PSRAM MSPI, LP mailbox and PARL_IO's TX_CS_CFG are
    /// missing), so those blocks have to be added back by hand afterwards.
    SvdToYaml {
        /// Path to the SVD file (default: esp32p4.svd in workspace root)
        #[arg(short, long)]
        svd: Option<PathBuf>,

        /// Output YAML path (default: esp32p4.yaml in workspace root)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Assemble the wake stub listing and compare it with the byte array in
    /// `esp32p4-hal`
    ///
    /// The stub is hand-written RISC-V assembly that ends up as a `const`
    /// array. This rebuilds it from the listing and reports the first byte that
    /// differs, so the array cannot drift away from the code it came from.
    /// Needs `clang` (or another assembler that takes the same flags) on PATH.
    StubImage {
        /// Assembly listing (default: esp32p4-hal/src/wake_stub/stub.S)
        #[arg(long)]
        listing: Option<PathBuf>,

        /// Source file holding the array (default: esp32p4-hal/src/wake_stub.rs)
        #[arg(long)]
        source: Option<PathBuf>,

        /// Assembler to run (default: clang)
        #[arg(long, default_value = "clang")]
        assembler: String,

        /// Rewrite the array instead of only checking it
        #[arg(long)]
        write: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::GenPac {
            yaml,
            output,
            no_check,
            check,
        } => gen_pac(yaml, output, no_check, check),
        Commands::SvdToYaml { svd, output } => svd_to_yaml(svd, output),
        Commands::StubImage {
            listing,
            source,
            assembler,
            write,
        } => {
            let root = workspace_root();
            let listing = listing.unwrap_or_else(|| root.join("esp32p4-hal/src/wake_stub/stub.S"));
            let source = source.unwrap_or_else(|| root.join("esp32p4-hal/src/wake_stub.rs"));
            stub_image::run(&listing, &source, &assembler, write)
        }
    }
}

fn workspace_root() -> PathBuf {
    let output = Command::new(env!("CARGO"))
        .args(["locate-project", "--workspace", "--message-format=plain"])
        .output()
        .expect("Failed to run cargo locate-project");

    let path = String::from_utf8(output.stdout).expect("Invalid UTF-8");
    PathBuf::from(path.trim())
        .parent()
        .expect("Cargo.toml has no parent")
        .to_path_buf()
}

fn gen_pac(
    yaml_path: Option<PathBuf>,
    output: Option<PathBuf>,
    no_check: bool,
    check: bool,
) -> Result<()> {
    let root = workspace_root();

    let yaml_path = yaml_path.unwrap_or_else(|| root.join("esp32p4.yaml"));
    let output_path = output.unwrap_or_else(|| root.join("esp32p4-pac/src/generated"));

    println!("Generating PAC from: {}", yaml_path.display());
    println!("Output directory: {}", output_path.display());

    if !yaml_path.exists() {
        anyhow::bail!("Register map not found: {}", yaml_path.display());
    }

    let device = yaml::load(&yaml_path)?;

    if check {
        if no_check {
            anyhow::bail!("--check and --no-check are mutually exclusive");
        }
        return check_generated(&device, &output_path);
    }

    generator::generate_all(&device, &output_path).context("Failed to generate PAC code")?;
    format_generated(&output_path)?;

    println!("\n✓ PAC generated successfully!");

    if no_check {
        return Ok(());
    }

    // Check if it compiles
    println!("\nVerifying PAC compiles...");
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "-p",
            "esp32p4-pac",
            "--target",
            "riscv32imafc-unknown-none-elf",
        ])
        .current_dir(&root)
        .status()
        .context("Failed to build esp32p4-pac")?;

    if !status.success() {
        anyhow::bail!("PAC compilation failed");
    }

    println!("✓ PAC compiles successfully!");

    Ok(())
}

fn svd_to_yaml(svd: Option<PathBuf>, output: Option<PathBuf>) -> Result<()> {
    let root = workspace_root();

    let svd_path = svd.unwrap_or_else(|| root.join("esp32p4.svd"));
    let output_path = output.unwrap_or_else(|| root.join("esp32p4.yaml"));

    if !svd_path.exists() {
        anyhow::bail!("SVD file not found: {}", svd_path.display());
    }

    let device = svd_parser::parse_svd(&svd_path).context("Failed to parse SVD file")?;
    let text = yaml::to_yaml(&device);
    std::fs::write(&output_path, text)
        .with_context(|| format!("Failed to write {}", output_path.display()))?;

    println!(
        "✓ Wrote {} ({} peripherals, {} registers)",
        output_path.display(),
        device.peripherals.len(),
        device
            .peripherals
            .iter()
            .map(|p| p.registers.len())
            .sum::<usize>()
    );

    Ok(())
}

/// Generate the PAC into a temporary directory and compare it against the
/// checked-in `output_path`, without writing anything. Fails if they differ.
fn check_generated(device: &types::Device, output_path: &Path) -> Result<()> {
    let tmp = std::env::temp_dir().join(format!("esp32p4-pac-check-{}", std::process::id()));

    // Clean up any stale temp dir from a previous run.
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).context("Failed to create temp dir")?;

    generator::generate_all(device, &tmp).context("Failed to generate PAC code")?;
    format_generated(&tmp)?;

    let result = compare_dirs(&tmp, output_path);
    let _ = std::fs::remove_dir_all(&tmp);
    result?;

    println!("✓ Generated PAC is up to date with esp32p4.yaml");
    Ok(())
}

/// Format all generated `.rs` files under `dir` with `rustfmt`.
///
/// This keeps the checked-in generated code identical to `cargo fmt --all`
/// output, so the formatting CI check stays green without relying on the
/// nightly-only `ignore` config option. Both `gen-pac` (writes) and
/// `gen-pac --check` (temporary directory) apply this so their outputs always
/// compare equal.
fn format_generated(dir: &Path) -> Result<()> {
    fn collect_rs(dir: &Path, files: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_rs(&path, files);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
    }

    let mut files = Vec::new();
    collect_rs(dir, &mut files);
    if files.is_empty() {
        return Ok(());
    }

    let status = Command::new("rustfmt")
        .arg("--edition")
        .arg("2024")
        .args(&files)
        .status()
        .context("Failed to run rustfmt on generated code")?;
    if !status.success() {
        anyhow::bail!("rustfmt failed on generated code");
    }
    Ok(())
}

/// Recursively compare the contents of two directories.
fn compare_dirs(a: &Path, b: &Path) -> Result<()> {
    fn collect(dir: &Path) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).context("Failed to read directory")? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                files.extend(collect(&path)?);
            } else {
                files.push(path);
            }
        }
        Ok(files)
    }

    let a_files = collect(a)?;
    let b_files = collect(b)?;

    if a_files.len() != b_files.len() {
        anyhow::bail!(
            "Generated file count differs: regenerated has {}, checked-in has {}\n  run `cargo xtask gen-pac` to update",
            a_files.len(),
            b_files.len()
        );
    }

    for fa in &a_files {
        let rel_path = fa.strip_prefix(a).expect("temp file inside temp dir");
        let fb = b.join(rel_path);

        if !fb.exists() {
            anyhow::bail!(
                "Checked-in generated file is missing: {}\n  run `cargo xtask gen-pac` to update",
                rel_path.display()
            );
        }

        let fa_content = std::fs::read(fa)?;
        let fb_content = std::fs::read(&fb)?;
        if fa_content != fb_content {
            anyhow::bail!(
                "Generated PAC is out of date: {} differs\n  run `cargo xtask gen-pac` to update",
                rel_path.display()
            );
        }
    }

    Ok(())
}
