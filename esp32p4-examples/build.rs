use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    // Each transport defines defmt's global logger symbols, so enabling both only
    // shows up as a wall of "duplicate symbol: _defmt_acquire" link errors.
    if env::var_os("CARGO_FEATURE_DEFMT_RTT").is_some()
        && env::var_os("CARGO_FEATURE_DEFMT_USB").is_some()
    {
        panic!(
            "features `defmt-rtt` (RTT logger) and `defmt-usb` (USB Serial/JTAG logger) \
             are mutually exclusive: pick one, e.g. \
             `--no-default-features --features defmt-usb`"
        );
    }

    // `defmt` alone leaves the logging macros without a logger, which surfaces
    // as an "undefined reference to `_defmt_acquire`" deep in the link.
    if env::var_os("CARGO_FEATURE_DEFMT").is_some()
        && env::var_os("CARGO_FEATURE_DEFMT_RTT").is_none()
        && env::var_os("CARGO_FEATURE_DEFMT_USB").is_none()
    {
        println!(
            "cargo:warning=feature `defmt` is enabled without a logger transport; \
             add `defmt-rtt` or `defmt-usb`"
        );
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out_dir.join("memory.x"), include_bytes!("memory.x")).unwrap();

    println!("cargo:rustc-link-search={}", out_dir.display());

    // Link the `defmt` linker script, which collects the interned format
    // strings into a single `.defmt` section that the host can decode.
    // `defmt.x` itself is provided by the `defmt` crate's build script, which
    // adds its output directory to the linker search path.
    if env::var_os("CARGO_FEATURE_DEFMT").is_some() {
        println!("cargo:rustc-link-arg=-Tdefmt.x");
    }
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rerun-if-changed=build.rs");

    // The LP firmware is another architecture, so Cargo cannot build it as a
    // dependency of this crate. Drive a nested Cargo instead: it uses the LP
    // crate's own target and linker script, and a private target directory so
    // the two builds do not fight over the same lock.
    let images = build_lp_images(&out_dir);
    println!("cargo:rustc-env=ESP32P4_LP_IMAGES={}", images.display());
}

/// Build every LP image and return the directory holding the ELFs.
fn build_lp_images(out_dir: &Path) -> PathBuf {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().to_path_buf();
    let lp_crate = root.join("esp32p4-lp");
    let firmware_crate = root.join("esp32p4-lp-examples");
    let target_dir = root.join("target").join("lp-build");
    let target = "riscv32imac-unknown-none-elf";

    // Cargo only watches a directory's own mtime, so list every file: an edit
    // to an LP source has to rebuild the image.
    rerun_if_changed(&lp_crate.join("src"));
    rerun_if_changed(&firmware_crate.join("src"));
    // The image list itself lives in the manifest: a new `[[bin]]` there has to
    // rebuild the images, or the HP side's `include_bytes!` looks for a file
    // that was never produced.
    println!(
        "cargo:rerun-if-changed={}",
        firmware_crate.join("Cargo.toml").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        lp_crate.join("lp-link.x").display()
    );

    let cargo = env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    let status = Command::new(&cargo)
        .current_dir(&root)
        .arg("build")
        .arg("--manifest-path")
        .arg(firmware_crate.join("Cargo.toml"))
        .args(["--target", target, "--bins", "--release"])
        .args(["--config", "profile.release.debug=0"])
        .arg("--target-dir")
        .arg(&target_dir)
        // Flags meant for the HP build must not leak into the LP one.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_TARGET_DIR")
        .status()
        .unwrap_or_else(|error| panic!("cannot run {cargo} for the LP images: {error}"));
    assert!(status.success(), "building the LP images failed");

    // Keep a copy next to this crate's build output so the path is stable even
    // if the workspace target directory moves.
    let built = target_dir.join(target).join("release");
    let staged = out_dir.join("lp-images");
    fs::create_dir_all(&staged).unwrap();
    // Every image the crate declares, so a new `[[bin]]` needs no change here.
    // The artifacts carry no extension (the target is a bare-metal one), and the
    // `.d` files next to them are dependency lists.
    for entry in fs::read_dir(&built).unwrap().filter_map(Result::ok) {
        let path = entry.path();
        if path.is_file() && path.extension().is_none() {
            let name = path.file_name().unwrap();
            fs::copy(&path, staged.join(name).with_extension("elf")).unwrap();
        }
    }
    staged
}

fn rerun_if_changed(path: &Path) {
    if path.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(path).unwrap().filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.path());
        for entry in entries {
            rerun_if_changed(&entry.path());
        }
    } else {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}
