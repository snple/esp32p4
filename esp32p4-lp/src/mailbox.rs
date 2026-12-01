//! LP mailbox (TRM chapter 24).
//!
//! Writing any message register raises the raw bit of the same index in *both*
//! interrupt banks, whichever core did the write. Each core therefore enables
//! and clears only the messages it consumes:
//!
//! | Direction | Message | Enabled by | Cleared by |
//! |-----------|---------|------------|------------|
//! | HP -> LP | `MSG_CMD` | LP | LP |
//! | LP -> HP | `MSG_REPLY` | HP | HP |
//!
//! The block is not in the vendor register map; it lives in `esp32p4.yaml` and
//! `cargo xtask gen-pac` folds it into the PAC. The sixteen message registers
//! come out as `mb_message0..15`, which cannot be indexed, so they are reached
//! through a computed offset with the stride pinned by `offset_of!`.

use esp32p4_pac::common::VolatileCell;
use esp32p4_pac::{LP_MB, lp_mb};

/// Number of message registers.
pub const MESSAGES: usize = 16;

/// Message index the HP core writes a command into.
pub const MSG_CMD: usize = 0;
/// Message index the LP core writes a reply into.
pub const MSG_REPLY: usize = 1;
/// Message index the LP core raises an event on.
pub const MSG_EVENT: usize = 2;

const _: () = assert!(core::mem::offset_of!(lp_mb::RegisterBlock, mb_message0) == 0);
const _: () = assert!(core::mem::offset_of!(lp_mb::RegisterBlock, mb_message15) == 0x3c);
const _: () = assert!(core::mem::offset_of!(lp_mb::RegisterBlock, mb_lp_int_raw) == 0x40);
const _: () = assert!(core::mem::offset_of!(lp_mb::RegisterBlock, mb_hp_int_raw) == 0x50);
const _: () = assert!(core::mem::offset_of!(lp_mb::RegisterBlock, mb_reg_clk_en) == 0x60);

fn block() -> &'static lp_mb::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_MB::PTR }
}

fn message_reg(index: usize) -> &'static VolatileCell<u32> {
    assert!(index < MESSAGES, "no such mailbox message");
    // SAFETY: 0 <= index < 16, so the offset stays inside the message array.
    unsafe { &*((LP_MB::PTR as *const u8).add(4 * index) as *const VolatileCell<u32>) }
}

/// A handle on the mailbox registers, usable from either core.
#[derive(Clone, Copy)]
pub struct Mailbox;

impl Mailbox {
    /// Gates the register clock on.
    ///
    /// The HP side does this while bringing the LP core up; calling it again
    /// from the LP image is harmless.
    pub fn init() -> Self {
        block().mb_reg_clk_en.modify_bits(|v| v | 1);
        Self
    }

    /// Alias for [`init`](Self::init), for code that treats the handle as a
    /// view rather than something to bring up.
    pub fn new() -> Self {
        Self::init()
    }

    /// Gates the mailbox clock on.
    pub fn enable_clock(&self) {
        block().mb_reg_clk_en.modify_bits(|v| v | 1);
    }

    /// Reads message `index`.
    pub fn message(&self, index: usize) -> u32 {
        message_reg(index).read_bits()
    }

    /// Reads message `index`.
    pub fn receive(&self, index: usize) -> u32 {
        self.message(index)
    }

    /// Writes message `index`.
    ///
    /// This also raises the corresponding raw bit in both cores' interrupt
    /// banks; clear the bank bit you own when you are done with it.
    pub fn send(&self, index: usize, value: u32) {
        message_reg(index).write_bits(value);
    }

    /// Messages waiting for the LP core.
    pub fn lp_pending(&self) -> u16 {
        block().mb_lp_int_raw.read_bits() as u16
    }

    /// Messages waiting for the HP core.
    pub fn hp_pending(&self) -> u16 {
        block().mb_hp_int_raw.read_bits() as u16
    }

    /// Messages waiting for the HP core.
    pub fn pending(&self) -> u16 {
        self.hp_pending()
    }

    /// Messages waiting for the LP core.
    pub fn pending_lp(&self) -> u16 {
        self.lp_pending()
    }

    /// Clears LP-side raw bits.
    pub fn clear_lp(&self, mask: u16) {
        block().mb_lp_int_clr.write_bits(u32::from(mask));
    }

    /// Clears HP-side raw bits.
    pub fn clear_hp(&self, mask: u16) {
        block().mb_hp_int_clr.write_bits(u32::from(mask));
    }

    /// Clears HP-side raw bits.
    pub fn clear(&self, mask: u16) {
        self.clear_hp(mask);
    }

    /// Enables LP-side interrupt bits.
    pub fn enable_lp(&self, mask: u16) {
        block().mb_lp_int_ena.modify_bits(|v| v | u32::from(mask));
    }

    /// Enables HP-side interrupt bits.
    pub fn enable_hp(&self, mask: u16) {
        block().mb_hp_int_ena.modify_bits(|v| v | u32::from(mask));
    }
}

impl Default for Mailbox {
    fn default() -> Self {
        Self::new()
    }
}
