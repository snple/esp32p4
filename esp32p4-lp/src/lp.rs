//! The LP-side half of the crate: runtime plus the peripheral drivers an LP
//! image may use.
//!
//! This module is only compiled for the LP core (`riscv32imac-unknown-none-elf`,
//! selected by the build script). The HP core compiles the `hp` module instead.
//!
//! A firmware crate gets everything by depending on `esp32p4-lp` and building
//! for that target:
//!
//! ```toml
//! [dependencies]
//! esp32p4-lp = { path = "..." }
//!
//! [[bin]]
//! name = "my-lp-image"
//! path = "src/main.rs"
//! ```
//!
//! ```ignore
//! #![no_std]
//! #![no_main]
//!
//! use esp32p4_lp::abi::{LpShared, LP_SHARED_ADDR};
//!
//! #[unsafe(no_mangle)]
//! pub extern "C" fn main() -> ! {
//!     let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
//!     shared.publish_running();
//!     loop { /* ... */ }
//! }
//! ```
//!
//! The bundled demos in `esp32p4-lp-examples` are built against this crate by
//! the `lp_core` example's build script, so they only need the normal `lp`
//! module and no intermediate crate.

pub mod adc;
pub mod clock;
pub mod delay;
pub mod gpio;
pub mod i2c;
pub mod i2s;
pub mod interrupt;
pub mod panic;
pub mod pmu;
pub mod regi2c;
pub mod start;
pub mod timer;
pub mod touch;
pub mod tsens;
pub mod uart;
pub mod vad;
pub mod wdt;

/// The LP mailbox, shared with the HP side.
pub use crate::mailbox;
