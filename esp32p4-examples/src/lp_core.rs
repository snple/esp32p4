//! Runs an image on the LP core and talks to it.
//!
//! Four checks, each printing `PASS` or `FAIL`:
//!
//! 1. **boot** — the heartbeat image publishes itself and the counter keeps
//!    moving, so the LP core is really executing from LP SRAM;
//! 2. **ping-pong** — 100 mailbox round trips through message 0 and message 1
//!    come back with the expected values;
//! 3. **blink** — the LP image toggles LP GPIO2; the output register changing
//!    proves the GPIO path runs, and the board LED shows the pad routing;
//! 4. **stop** — asking the PMU to sleep the core is followed by the core
//!    reporting itself as asleep.
//!
//! The LP images live in `esp32p4-lp-examples`; this crate's build script
//! compiles them for the LP core, so `cargo run --bin lp_core` is enough.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::delay;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::{Config, LpCore, LpMailbox, LpStatus};

const PING_PONG_ROUNDS: u32 = 100;

// The build script compiles these from `esp32p4-lp-examples` for the LP core
// and copies them into this crate's OUT_DIR.
const LP_HELLO: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_hello.elf"));
const LP_PINGPONG: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_pingpong.elf"));
const LP_BLINK: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_blink.elf"));

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    let config = Config::default();
    defmt::info!("LP core at {} Hz", config.clock.frequency_hz());

    defmt::info!("initialising the LP core");
    let mut lp = LpCore::init(dp.LP_PERI, dp.LP_SYS, dp.PMU, &dp.LP_AON_CLKRST, config);
    defmt::info!(
        "LP core out of reset, reset cause {:#04x}",
        lp.reset_cause()
    );

    check_boot(&mut lp);
    check_ping_pong(&mut lp);
    check_blink(&mut lp);
    check_stop(&mut lp);

    loop {
        let shared = lp.shared();
        defmt::info!(
            "idle: {:?}, heartbeat {}, reset cause {:#04x}",
            lp.status(),
            shared.heartbeat(),
            lp.reset_cause()
        );
        delay::delay_ms(1_000);
    }
}

fn check_boot(lp: &mut LpCore<'_>) {
    if let Err(error) = lp.load_elf(LP_HELLO) {
        defmt::error!("boot: load failed: {:?}", error);
        return;
    }
    if let Err(error) = lp.start() {
        defmt::error!(
            "boot: start failed: {:?} (status {:?}, reset cause {:#04x})",
            error,
            lp.status(),
            lp.reset_cause()
        );
        return;
    }

    let shared = lp.shared();
    let first = shared.heartbeat();
    delay::delay_ms(100);
    let second = shared.heartbeat();

    defmt::info!(
        "boot: status {:?}, heartbeat {} -> {}, reset cause {:#04x}",
        lp.status(),
        first,
        second,
        lp.reset_cause()
    );
    let ok = lp.status() == LpStatus::Running && second.wrapping_sub(first) > 1;
    report("boot", ok);
}

fn check_ping_pong(lp: &mut LpCore<'_>) {
    if let Err(error) = lp.load_elf(LP_PINGPONG) {
        defmt::error!("ping-pong: load failed: {:?}", error);
        return;
    }
    if let Err(error) = lp.start() {
        defmt::error!("ping-pong: start failed: {:?}", error);
        return;
    }

    let mailbox = LpMailbox::init();
    let mut ok = true;
    for round in 0..PING_PONG_ROUNDS {
        mailbox.send(0, round);
        // The LP image polls, so give it a bounded number of tries to answer.
        let mut answered = false;
        for _ in 0..10_000 {
            if mailbox.pending() & (1 << 1) != 0 {
                let reply = mailbox.receive(1);
                mailbox.clear(1 << 1);
                if reply != round.wrapping_add(1) {
                    defmt::error!("ping-pong: round {} got {}", round, reply);
                    ok = false;
                }
                answered = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !answered {
            defmt::error!("ping-pong: round {} timed out", round);
            ok = false;
            break;
        }
    }

    defmt::info!(
        "ping-pong: {} rounds, heartbeat {}",
        PING_PONG_ROUNDS,
        lp.shared().heartbeat()
    );
    report("ping-pong", ok);
}

fn check_blink(lp: &mut LpCore<'_>) {
    if let Err(error) = lp.load_elf(LP_BLINK) {
        defmt::error!("blink: load failed: {:?}", error);
        return;
    }
    if let Err(error) = lp.start() {
        defmt::error!("blink: start failed: {:?}", error);
        return;
    }

    // The LP image owns LP GPIO2; watching its output register proves the image
    // is executing the GPIO path, and the board's LED shows the pad routing.
    const LED: u32 = 1 << 2;
    let mut last = lp_gpio_out() & LED != 0;
    let mut transitions = 0u32;
    for _ in 0..60 {
        delay::delay_ms(50);
        let now = lp_gpio_out() & LED != 0;
        if now != last {
            transitions += 1;
            last = now;
        }
    }

    defmt::info!(
        "blink: {} transitions on LP GPIO2 in 3 s, heartbeat {}",
        transitions,
        lp.shared().heartbeat()
    );
    report("blink", transitions >= 2);
}

fn check_stop(lp: &mut LpCore<'_>) {
    lp.stop();
    delay::delay_ms(10);
    let stopped = lp.status() != LpStatus::Running;
    defmt::info!("stop: status {:?}", lp.status());
    report("stop", stopped);
}

fn report(name: &str, ok: bool) {
    if ok {
        defmt::info!("{}: PASS", name);
    } else {
        defmt::error!("{}: FAIL", name);
    }
}

/// The LP GPIO output register, as seen from the HP side.
///
/// The LP image owns the pin; this side only watches its output bit, because a
/// changing bit is what proves the LP image is running the GPIO path.
fn lp_gpio_out() -> u32 {
    // SAFETY: a fixed MMIO block, read-only from here.
    unsafe { (&*esp32p4_pac::LP_GPIO::PTR).out.read_bits() }
}
