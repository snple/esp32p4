//! Isochronous stream on either USB OTG port.
//!
//! Plug a device with an isochronous endpoint (a USB audio interface, a
//! microphone, a webcam) into one of the two OTG ports: the full-speed one
//! (D+ on GPIO27, D− on GPIO26) or the high-speed one (internal UTMI+ PHY, no
//! GPIOs). The example enumerates whatever shows up, prints the descriptor tree
//! it found, selects the alternate setting that carries the first isochronous
//! endpoint and streams it for two seconds: packets, bytes and dropped intervals
//! appear on the USB Serial/JTAG console.
//!
//! The full-speed port has no VBUS switch of its own: the board has to feed 5 V
//! to the connector. On a board without one, power the device through a powered
//! hub.
//!
//! Everything is printed as text: the USB Serial/JTAG port of this board
//! re-enumerates while a device is plugged in, and a lost chunk of text is
//! readable while a lost chunk of `defmt` frames is not.
//!
//! ```text
//! cargo run --bin usb_host_iso
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_usb::endpoint::{Direction, EndpointType};
use esp32p4_usb::host::descriptor::EndpointDescriptor;
use esp32p4_usb::host::{Device, Host, HostController, HostError, IsoPipe};
use esp32p4_usb::{FsResources, HsResources, Request, UsbHostFs, UsbHostHs};

/// How long one stream is measured.
const RUN_MS: u64 = 2000;

/// Longest isochronous packet of a full-speed endpoint.
const MAX_PACKET: usize = 1023;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    let fs = UsbHostFs::new(FsResources {
        clkrst: &dp.HP_SYS_CLKRST,
        lp_aon_clkrst: &dp.LP_AON_CLKRST,
        usb_wrap: &dp.USB_WRAP,
        gpio: &dp.GPIO,
        io_mux: &dp.IO_MUX,
    });
    let hs = UsbHostHs::new(HsResources {
        clkrst: &dp.HP_SYS_CLKRST,
        lp_aon_clkrst: &dp.LP_AON_CLKRST,
        hp_sys: &dp.HP_SYS,
        lp_sys: &dp.LP_SYS,
    });

    let _ = writeln!(serial, "waiting for a device on either OTG port");

    let mut buffer = [0u8; MAX_PACKET];
    let mut fs_reported = None;
    let mut hs_reported = None;
    loop {
        serve(
            "FS",
            &Host::new(&fs),
            &mut serial,
            &mut buffer,
            &mut fs_reported,
        );
        serve(
            "HS",
            &Host::new(&hs),
            &mut serial,
            &mut buffer,
            &mut hs_reported,
        );
        delay::delay_ms(100);
    }
}

/// Stream the isochronous endpoint of whatever is attached to `host`.
///
/// Returns when the device went away or had nothing to stream, so the caller can
/// look at the other port; `reported` keeps the port quiet until something
/// changes.
fn serve<C: HostController>(
    port: &str,
    host: &Host<'_, C>,
    serial: &mut UsbSerialJtag,
    buffer: &mut [u8],
    reported: &mut Option<HostError>,
) {
    if !host.port().connected {
        if *reported != Some(HostError::Disconnected) {
            let _ = writeln!(serial, "{port}: no device attached");
            *reported = Some(HostError::Disconnected);
        }
        return;
    }

    let device = match host.enumerate() {
        Ok(device) => device,
        Err(error) => {
            if *reported != Some(error) {
                let _ = writeln!(serial, "{port}: {error:?}");
                *reported = Some(error);
            }
            return;
        }
    };

    *reported = None;
    let descriptor = device.descriptor();
    let _ = writeln!(
        serial,
        "{port}: device {:04x}:{:04x} at address {}",
        descriptor.vendor_id,
        descriptor.product_id,
        device.address().raw()
    );

    if device.set_configuration(1).is_err() {
        let _ = writeln!(serial, "{port}: SET_CONFIGURATION failed");
        return;
    }

    let candidate = match find_iso(serial, &device) {
        Some(candidate) => candidate,
        None => {
            let _ = writeln!(serial, "{port}: no isochronous endpoint in this device");
            delay::delay_ms(500);
            return;
        }
    };

    if candidate.alternate != 0 {
        let request = Request::set_interface(candidate.interface, candidate.alternate);
        if device.control(&request, &mut []).is_err() {
            let _ = writeln!(serial, "{port}: SET_INTERFACE failed");
            delay::delay_ms(500);
            return;
        }
    }

    let pipe = match device.open_iso(&candidate.endpoint) {
        Ok(pipe) => pipe,
        Err(error) => {
            let _ = writeln!(serial, "{port}: open failed: {error:?}");
            delay::delay_ms(500);
            return;
        }
    };

    stream(port, serial, &pipe, buffer);
}

/// Print the last measurement until the stream stops working.
fn stream<C: HostController>(
    port: &str,
    serial: &mut UsbSerialJtag,
    pipe: &IsoPipe<'_, C>,
    buffer: &mut [u8],
) {
    let length = usize::from(pipe.max_packet()).min(buffer.len());
    let direction = pipe.address().direction();
    let _ = writeln!(
        serial,
        "{port}: endpoint {:#04x} {direction:?}, {} bytes every {} ms",
        pipe.address().raw(),
        length,
        pipe.interval()
    );

    loop {
        let (packets, drops, bytes, millis) = if direction == Direction::In {
            stream_in(pipe, &mut buffer[..length])
        } else {
            buffer[..length].fill(0);
            stream_out(pipe, &buffer[..length])
        };

        let _ = writeln!(
            serial,
            "{port}: {packets} packets, {bytes} bytes, {drops} dropped intervals in {millis} ms"
        );

        if packets == 0 && drops == 0 {
            // The pipe reported nothing at all: the device is gone.
            let _ = writeln!(serial, "{port}: stream stopped");
            return;
        }
    }
}

/// What [`find_iso`] picked.
struct Candidate {
    interface: u8,
    alternate: u8,
    endpoint: EndpointDescriptor,
}

/// Print the descriptor tree and pick the first isochronous endpoint, preferring
/// an IN one because a stream the host can read sounds more interesting than
/// one it has to produce.
fn find_iso<C: HostController>(
    serial: &mut UsbSerialJtag,
    device: &Device<'_, C>,
) -> Option<Candidate> {
    let mut best: Option<Candidate> = None;

    for interface in device.configuration().interfaces() {
        let _ = writeln!(
            serial,
            "interface {} alt {} class {:02x}/{:02x}/{:02x}, {} endpoints",
            interface.number(),
            interface.alternate_setting(),
            interface.class(),
            interface.sub_class(),
            interface.protocol(),
            interface.endpoint_count()
        );

        for endpoint in interface.endpoints() {
            let kind = endpoint.transfer_type();
            let _ = writeln!(
                serial,
                "  endpoint {:#04x}: {:?}, {} bytes, interval {}",
                endpoint.address.raw(),
                kind,
                endpoint.max_packet,
                endpoint.interval
            );
            if !matches!(kind, EndpointType::Isochronous { .. }) {
                continue;
            }
            let is_in = endpoint.address.direction() == Direction::In;
            let replace = match &best {
                None => true,
                Some(chosen) => is_in && chosen.endpoint.address.direction() == Direction::Out,
            };
            if replace {
                best = Some(Candidate {
                    interface: interface.number(),
                    alternate: interface.alternate_setting(),
                    endpoint,
                });
            }
        }
    }

    best
}

/// Read packets for [`RUN_MS`] and report what arrived.
fn stream_in<C: HostController>(pipe: &IsoPipe<'_, C>, buffer: &mut [u8]) -> (u32, u32, u64, u32) {
    let (mut packets, mut drops, mut bytes) = (0u32, 0u32, 0u64);
    let start = delay::micros();

    while delay::micros() - start < RUN_MS {
        match pipe.read(buffer) {
            // The interval passed without data; an isochronous stream tolerates
            // that and the next packet follows a millisecond later anyway.
            Ok(0) => drops += 1,
            Ok(length) => {
                packets += 1;
                bytes += length as u64;
            }
            Err(_) => break,
        }
        pace(pipe);
    }

    (packets, drops, bytes, elapsed_millis(start))
}

/// Send packets for [`RUN_MS`] and report how many went out.
fn stream_out<C: HostController>(pipe: &IsoPipe<'_, C>, packet: &[u8]) -> (u32, u32, u64, u32) {
    let (mut packets, mut drops, mut bytes) = (0u32, 0u32, 0u64);
    let start = delay::micros();

    while delay::micros() - start < RUN_MS {
        let before = delay::micros();
        // A send has no acknowledgement, so an interval the core could not use
        // looks the same as one it did; a packet whose interval took much longer
        // than a frame is the one that did not make it.
        let sent = pipe.write(packet).is_ok();
        let elapsed = delay::micros() - before;
        if sent && elapsed < 2_000 {
            packets += 1;
            bytes += packet.len() as u64;
        } else {
            drops += 1;
        }
        pace(pipe);
    }

    (packets, drops, bytes, elapsed_millis(start))
}

/// Microseconds since `start`, in whole milliseconds.
fn elapsed_millis(start: u64) -> u32 {
    ((delay::micros() - start) / 1000) as u32
}

/// Wait out the frames an endpoint with `bInterval` above one skips.
fn pace<C: HostController>(pipe: &IsoPipe<'_, C>) {
    // The driver already waits for the next frame before every packet, so only
    // the frames the interval skips are left.
    for _ in 1..pipe.interval() {
        delay::delay_ms(1);
    }
}
