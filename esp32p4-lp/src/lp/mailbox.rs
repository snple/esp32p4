//! LP-side mailbox access.
//!
//! Writing any message register raises the raw bit of the same index in *both*
//! interrupt banks, whichever core did the write. Each core therefore enables
//! and clears only the messages it consumes:
//!
//! | Direction | Message | Enabled by | Cleared by |
//! |-----------|---------|------------|------------|
//! | HP -> LP | `0` | LP (`lp_int_ena`) | LP (`lp_int_clr`) |
//! | LP -> HP | `1` | HP (`hp_int_ena`) | HP (`hp_int_clr`) |
//!
//! The HP side lives in `esp32p4_lp::LpMailbox`; this is the LP
//! view of the same block.

use crate::regs::{MailboxBlock, mailbox};

/// Message index the HP core writes a command into.
pub const MSG_CMD: usize = 0;
/// Message index the LP core writes the reply into.
pub const MSG_REPLY: usize = 1;
/// Message index the LP core raises an event on.
pub const MSG_EVENT: usize = 2;

/// A handle on the shared mailbox registers.
#[derive(Clone, Copy)]
pub struct Mailbox {
    regs: &'static MailboxBlock,
}

impl Mailbox {
    /// Take the mailbox view.
    pub fn init() -> Self {
        Self { regs: mailbox() }
    }

    /// Gate the mailbox clock on.
    ///
    /// The HP side already does this while bringing the LP core up; calling it
    /// again from the LP image is harmless.
    pub fn enable_clock(&self) {
        self.regs.reg_clk_en.set(1);
    }

    /// Read message `index`.
    pub fn message(&self, index: usize) -> u32 {
        assert!(index < self.regs.message.len(), "no such mailbox message");
        self.regs.message[index].read()
    }

    /// Write message `index`.
    ///
    /// This also raises the corresponding raw bit in both cores' interrupt
    /// banks; clear the bank bit you own when you are done with it.
    pub fn send(&self, index: usize, value: u32) {
        assert!(index < self.regs.message.len(), "no such mailbox message");
        self.regs.message[index].write(value);
    }

    /// Messages waiting for the LP core.
    pub fn lp_pending(&self) -> u16 {
        self.regs.lp_int_raw.read() as u16
    }

    /// Messages waiting for the HP core.
    pub fn hp_pending(&self) -> u16 {
        self.regs.hp_int_raw.read() as u16
    }

    /// Clear LP-side raw bits.
    pub fn clear_lp(&self, mask: u16) {
        self.regs.lp_int_clr.write(mask as u32);
    }

    /// Clear HP-side raw bits.
    pub fn clear_hp(&self, mask: u16) {
        self.regs.hp_int_clr.write(mask as u32);
    }

    /// Enable LP-side interrupt bits.
    pub fn enable_lp(&self, mask: u16) {
        self.regs.lp_int_ena.set(mask as u32);
    }

    /// Enable HP-side interrupt bits.
    pub fn enable_hp(&self, mask: u16) {
        self.regs.hp_int_ena.set(mask as u32);
    }
}

impl Default for Mailbox {
    fn default() -> Self {
        Self::new()
    }
}
