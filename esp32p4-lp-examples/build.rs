//! Build script for `esp32p4-lp-examples`.
//!
//! Nothing is generated: the only job is to link every image with the LP
//! linker script and the matching linker flags. `esp32p4-lp/lp-link.x` places
//! the vector table at 0x5010_8000, the reset vector at +0x80 and the stack
//! below the shared window, so a plain `cargo build` produces a loadable image.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.starts_with("riscv32imac") {
        return;
    }

    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg=-T{manifest}/../esp32p4-lp/lp-link.x");
    println!("cargo:rustc-link-arg=--nmagic");
    println!("cargo:rerun-if-changed={manifest}/../esp32p4-lp/lp-link.x");
}
