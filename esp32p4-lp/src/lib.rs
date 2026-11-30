//! ESP32-P4 LP core support: runtime, LP-side HAL and the HP-side controller.
//!
//! The crate is split by target, because the two cores run different code:
//!
//! | Target | Modules | Role |
//! |--------|---------|------|
//! | `riscv32imafc-unknown-none-elf` (HP) | `hp` | load, start, stop and supervise the LP core; talk to it over the mailbox |
//! | `riscv32imac-unknown-none-elf` (LP) | `lp` | startup, vector table, trap entry, LP GPIO/mailbox/delay drivers |
//! | both | [`abi`], [`regs`] | shared-memory layout and the raw register views |
//!
//! The crate carries no prebuilt firmware: an application embeds its own LP
//! image and hands the ELF or raw binary to [`LpCore`]:
//!
//! ```ignore
//! let mut lp = LpCore::init(dp.LP_PERI, dp.LP_SYS, dp.PMU, &dp.LP_AON_CLKRST, Config::default());
//! lp.load_elf(include_bytes!("../my-lp-image.elf")).unwrap();
//! lp.start().unwrap();
//! ```
//!
//! The demo images live in the separate `esp32p4-lp-examples` crate; the
//! `lp_core` example's build script builds them, not this crate's.
//!
//! The design notes — memory map, boot paths, the shared ABI and the phased
//! bring-up — live in `docs/lp-core.md`.

#![no_std]

/// The register definitions this crate builds on, re-exported so an LP image
/// can reach a register the drivers do not wrap without a second dependency.
pub use esp32p4_pac;

pub mod abi;
pub mod mailbox;

pub use abi::{LpShared, LpState};
pub use mailbox::Mailbox;

#[cfg(not(lp_target))]
mod elf;
#[cfg(not(lp_target))]
mod hp;
#[cfg(not(lp_target))]
pub use hp::{
    BootMode, Config, Error, LpClockSource, LpCore, LpFault, LpMailbox, LpStatus, SHARED_ADDR,
    WAKEUP_HP_CPU, release_lp_pad,
};

#[cfg(lp_target)]
pub mod lp;
