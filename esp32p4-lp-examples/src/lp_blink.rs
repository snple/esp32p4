//! Drives LP GPIO2 from the LP core alone; the HP core only loads and starts it.

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::delay::Delay;
use esp32p4_lp::lp::gpio::LpOutput;

const LED_PIN: u8 = 2;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let mut led = LpOutput::new(LED_PIN);
    let delay = Delay::approximate_40mhz();

    let mut beat = 0u32;
    loop {
        led.toggle();
        beat = beat.wrapping_add(1);
        shared.set_heartbeat(beat);
        delay.delay_ms(500);
    }
}
