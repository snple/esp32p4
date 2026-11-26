//! Build script for `esp32p4-lp`.
//!
//! Its only job is to pick the half of the crate to compile: `cfg(lp_target)`
//! selects the LP-side runtime when the target is `riscv32imac-unknown-none-elf`,
//! and the HP-side controller otherwise. Images and their linker script live in
//! `esp32p4-lp-examples`, so nothing here builds firmware.

fn main() {
    println!("cargo:rustc-check-cfg=cfg(lp_target)");
    println!("cargo:rerun-if-changed=build.rs");

    let target = std::env::var("TARGET").unwrap_or_default();
    if target.starts_with("riscv32imac") {
        println!("cargo:rustc-cfg=lp_target");
    }
}
