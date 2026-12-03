//! Mailbox echo: the HP core writes message 0, this image answers on message 1.
//!
//! Both sides poll instead of taking the mailbox interrupt, which keeps the
//! image free of an interrupt-controller setup.

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::mailbox::{self, Mailbox};

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let mailbox = Mailbox::init();
    mailbox.enable_clock();
    mailbox.enable_lp(1 << mailbox::MSG_CMD);
    mailbox.clear_lp(u16::MAX);

    let mut beat = 0u32;
    loop {
        if mailbox.lp_pending() & (1 << mailbox::MSG_CMD) != 0 {
            let value = mailbox.message(mailbox::MSG_CMD);
            mailbox.clear_lp(1 << mailbox::MSG_CMD);
            mailbox.send(mailbox::MSG_REPLY, value.wrapping_add(1));

            beat = beat.wrapping_add(1);
            shared.set_heartbeat(beat);
        }
    }
}
