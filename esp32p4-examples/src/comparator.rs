//! The analogue comparators, as far as this board lets them be checked.
//!
//! [`Comparator0`] wraps `LP_SYS.PAD_COMP0`: power (`XPD_COMPn`), the reference
//! mode and the reference ladder. What this example verifies is that
//! configuration — every field is written and read back — plus the edge latches
//! in `GPIO.INT_RAW`, which a caller can watch live at the end.
//!
//! **The comparison itself needs two voltages on the comparator's pads, and this
//! board cannot supply them.** The pads are GPIO51–54, which on this board all go
//! to the Ethernet PHY (GPIO51 is the PHY's reset line, the rest are its data
//! lines), and driving one from the GPIO output — the only stimulus to hand — is
//! not what the analogue path wants: the reference manual asks for a floating
//! pad, and the PHY fights the output driver. Measured with that trick: the
//! "either edge" flag can be made to latch, the per-direction latches answer
//! inconsistently, and the next run gives a different set. That is a bad
//! stimulus, not a verdict on the comparator.
//!
//! To check it for real, put a divider or a second supply on GPIO51 with the
//! comparator's internal reference somewhere in the middle (step 5 is
//! `0.5 × VDD_IO`), then watch the live lines at the end of the run: taking the
//! pad above the reference must set `rising`, below it `falling`.
//!
//! ```text
//! cargo build --release --bin comparator
//! ```
//!
//! Measured on the ESP32-P4 v3.2 board:
//!
//! ```text
//! comparator 0: pads (51, 52), enabled true, reference step Some(5) -> readback 5
//! reference step sweep: 0->0 1->1 2->2 3->3 4->4 5->5 6->6 7->7
//! external reference: internal_reference() None
//! configuration: ok
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::comparator::Comparator0;
use esp32p4_hal::delay;
use esp32p4_hal::gpio::Pins;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// The reference step the live display runs at: `0.5 × VDD_IO`, about 1.65 V.
const STEP: u8 = 5;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    let comparator = Comparator0::new(&pins);
    let mut ok = true;

    comparator.disable();
    ok &= !comparator.is_enabled();
    comparator.enable();
    ok &= comparator.is_enabled();

    comparator.set_internal_reference(STEP);
    let step = comparator.internal_reference();
    ok &= step == Some(STEP);
    let _ = writeln!(
        serial,
        "comparator 0: pads {:?}, enabled {}, reference step {:?} -> readback {}",
        Comparator0::pads(),
        comparator.is_enabled(),
        step,
        step.unwrap_or(0xff)
    );

    // Every step of the ladder, so a field that does not hold all three bits
    // shows up here instead of in a comparison nobody can check.
    let _ = write!(serial, "reference step sweep:");
    for step in 0..=7u8 {
        comparator.set_internal_reference(step);
        let readback = comparator.internal_reference();
        ok &= readback == Some(step);
        let _ = write!(serial, " {step}->{}", readback.unwrap_or(0xff));
    }
    let _ = writeln!(serial);

    comparator.set_external_reference();
    ok &= comparator.internal_reference().is_none();
    let _ = writeln!(
        serial,
        "external reference: internal_reference() {:?}",
        comparator.internal_reference()
    );

    let _ = writeln!(
        serial,
        "configuration: {}",
        if ok { "ok" } else { "FAILED: a field did not hold" }
    );

    // Back to the internal reference for the live display. The pads are left
    // alone: whatever is wired to them decides what the comparator sees.
    comparator.set_internal_reference(STEP);
    comparator.enable();
    let _ = pins;
    comparator.clear();
    comparator.set_interrupt_enabled(true);
    let _ = writeln!(
        serial,
        "watching edges on pads {:?} (needs a voltage on the main pad)",
        Comparator0::pads()
    );

    let mut rising = false;
    let mut falling = false;
    let mut changed = false;
    let mut beats = 0u32;
    loop {
        let edges = comparator.edges();
        let any = comparator.changed();
        if edges.rising || edges.falling || any {
            comparator.clear();
            rising |= edges.rising;
            falling |= edges.falling;
            changed |= any;
            let _ = writeln!(
                serial,
                "beat {beats}: falling {}, rising {}, either {any} — so far: falling {falling}, rising {rising}, either {changed}",
                edges.falling, edges.rising
            );
        }
        beats = beats.wrapping_add(1);
        delay::delay_ms(1_000);
    }
}
