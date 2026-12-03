//! Drives an I2S bus from the HP side and checks what the LP I2S received.
//!
//! The LP I2S is a receiver with no transmitter and no DMA: samples land in the
//! block's own memory, so the only way to feed it on a board with no codec is to
//! clock a bus into it by hand. This example does exactly that — BCK, WS and SD
//! are bit-banged from three HP pads, and the LP image reads the block's memory
//! and reports what arrived.
//!
//! Wiring is the shorted pairs the board already has, so nothing has to be
//! jumpered:
//!
//! | Signal | HP drives | LP reads (shorted partner) |
//! |--------|-----------|----------------------------|
//! | BCK | GPIO4 | GPIO5 |
//! | WS | GPIO7 | GPIO8 |
//! | SD | GPIO14 | GPIO15 |
//!
//! The pattern is `0xaaaa` / `0x5555` alternating on the left channel with its
//! complement on the right, which survives any byte or half-word order the
//! receiver applies: both values are unchanged by a byte swap.
//!
//! ```text
//! cargo run --release --bin lp_i2s
//! ```
//!
//! Measured on the ESP32-P4 v3.2 board:
//!
//! ```text
//! LP I2S_DATE 0x2305040, 320 frames per burst (97905 us / 98110 us)
//! msb aligned: 320 of 320 frames, 319 complementary, 319 alternated, first bad 0x00000000, first words 0x5555aaaa 0xaaaa5555
//! philips: 320 of 320 frames, 319 complementary, 319 alternated, first bad 0x00000000, first words 0x5555aaaa 0xaaaa5555
//! verdict: ok
//! ```
//!
//! One word per burst is the receiver's first, taken half-way through a frame,
//! and is not checked. In Philips mode the data lags the word-select edge by one
//! cell, so one frame more than asked for goes out — otherwise the last frame's
//! final bit would never be clocked.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::delay;
use esp32p4_hal::gpio::Pins;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::LpState;
use esp32p4_lp::{Config, LpCore};

const LP_I2S: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_i2s.elf"));

/// Pads the master drives.
const BCK_PIN: u32 = 4;
const WS_PIN: u32 = 7;
const SD_PIN: u32 = 14;

/// Half a bit clock period. 4 µs gives a 125 kHz BCK, i.e. 3.9 kHz frames —
/// slow enough that a busy-wait loop cannot smear the edges.
const HALF_PERIOD_US: u32 = 4;
/// Frames to send. Each is two 16-bit slots.
const FRAMES: u32 = 320;
/// How long to wait for the LP image, in 10 µs steps.
const WAIT_STEPS: u32 = 2_000_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);

    // The LP peripherals' clocks are opened from here: the LP image can set the
    // gates, but the bus clock and the pad clocks come from this side.
    let peri = &dp.LP_PERI;
    peri.clk_en.set_ck_en_lp_iomux();
    peri.clk_en.set_ck_en_lp_i2s();
    peri.clk_en.set_ck_en_lp_i2s_rx();
    let aon = &dp.LP_AON_CLKRST.lp_aonclkrst_lp_clk_po_en;
    aon.set_lp_aonclkrst_clk_lp_bus_oen();
    aon.set_lp_aonclkrst_clk_fast_oen();
    aon.set_lp_aonclkrst_clk_aon_fast_oen();
    aon.set_lp_aonclkrst_clk_slow_oen();
    aon.set_lp_aonclkrst_clk_aon_slow_oen();

    // A warm reset leaves the pads on the LP matrix; hand ours back first.
    for pin in [5, 8, 15] {
        esp32p4_lp::release_lp_pad(pin);
    }

    let mut bck = pins.pin::<BCK_PIN>();
    bck.into_output();
    let mut ws = pins.pin::<WS_PIN>();
    ws.into_output();
    let mut sd = pins.pin::<SD_PIN>();
    sd.into_output();
    bck.set_low();
    ws.set_high();
    sd.set_low();

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        &dp.LP_AON_CLKRST,
        Config::default(),
    );
    if let Err(error) = lp.load_elf(LP_I2S) {
        defmt::error!("load failed: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }
    let shared = lp.shared();
    // SAFETY: the LP core is stopped and the window is ordinary SRAM.
    unsafe { core::ptr::write_bytes(shared.addr() as *mut u8, 0, esp32p4_lp::abi::LP_SHARED_LEN) };
    if let Err(error) = lp.start() {
        defmt::error!("start failed: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }

    // Give the receiver a moment to reset its FIFOs before the bus moves.
    delay::delay_ms(1);

    // Burst A: the word-select edge with the most significant bit.
    let start_instant = delay::micros();
    send_burst(&mut sd, &mut ws, &mut bck, false);
    let msb_aligned_us = delay::micros() - start_instant;

    // The LP image re-arms for the second standard once it has drained the
    // first burst; wait for it rather than guessing.
    let mut steps = 0;
    while shared.heartbeat() < 2 && steps < WAIT_STEPS / 4 {
        steps += 1;
        delay::delay_us(10);
    }

    // Burst B: the edge one bit clock before the most significant bit.
    let start_instant = delay::micros();
    send_burst(&mut sd, &mut ws, &mut bck, true);
    let philips_us = delay::micros() - start_instant;

    let mut steps = 0;
    while shared.result() == 0 && steps < WAIT_STEPS {
        if shared.decoded_state() == Some(LpState::Fault) {
            break;
        }
        steps += 1;
        delay::delay_us(10);
    }
    if shared.decoded_state() == Some(LpState::Fault) {
        defmt::error!(
            "LP fault: cause {:#x} at {:#x}",
            shared.fault_cause(),
            shared.fault_pc()
        );
    }

    let _ = writeln!(
        serial,
        "LP I2S_DATE {:#x}, {FRAMES} frames per burst ({msb_aligned_us} us / {philips_us} us)",
        shared.slot(0)
    );
    let mut ok = true;
    for (name, base) in [("msb aligned", 1usize), ("philips", 8)] {
        let words = shared.slot(base);
        let complementary = shared.slot(base + 1);
        let alternated = shared.slot(base + 2);
        // Words the image stopped reading but the block still held: the burst
        // arrived, the reader just walked away first.
        let leftover = shared.slot(base + 4);
        let _ = writeln!(
            serial,
            "{name}: {} of {FRAMES} frames, {complementary} complementary, {alternated} alternated, first bad {:#010x}, first words {:#010x} {:#010x}",
            words + leftover,
            shared.slot(base + 3),
            shared.slot(base + 5),
            shared.slot(base + 6)
        );
        // One word per burst is unchecked by design: the receiver starts
        // mid-stream and its first shift is half a frame of whatever was on the
        // line.
        ok &= words + leftover >= FRAMES && complementary + 1 >= words && alternated + 1 >= words;
    }
    let _ = writeln!(serial, "verdict: {}", if ok { "ok" } else { "FAILED" });

    loop {
        delay::delay_ms(1_000);
    }
}

/// Sends `FRAMES` frames of the pattern on the bus.
///
/// `philips` picks where the word-select edge sits. Both waveforms are 32 bit
/// cells per frame with the word select low for the first sixteen; the
/// difference is that Philips lags the data by one cell, so cell `i` carries
/// bit `i - 1` and the frame's last bit arrives in the next frame's first cell.
fn send_burst(
    sd: &mut esp32p4_hal::gpio::Pin<SD_PIN>,
    ws: &mut esp32p4_hal::gpio::Pin<WS_PIN>,
    bck: &mut esp32p4_hal::gpio::Pin<BCK_PIN>,
    philips: bool,
) {
    let mut left: u16 = 0xaaaa;
    // The bit the line held before the burst; it is what the first cell of the
    // first frame carries in Philips mode.
    let mut carry = false;
    // Philips lags the data by one cell, so the last frame's final bit would
    // never be clocked: send one more frame than asked for.
    for _ in 0..FRAMES + u32::from(philips) {
        let frame = (u32::from(left) << 16) | u32::from(!left);
        for cell in 0..32u32 {
            if cell < 16 {
                ws.set_low();
            } else {
                ws.set_high();
            }
            let bit = if philips {
                match cell.checked_sub(1) {
                    Some(index) => (frame >> (31 - index)) & 1 != 0,
                    None => carry,
                }
            } else {
                (frame >> (31 - cell)) & 1 != 0
            };
            if bit {
                sd.set_high();
            } else {
                sd.set_low();
            }
            delay::delay_us(HALF_PERIOD_US);
            bck.set_high();
            delay::delay_us(HALF_PERIOD_US);
            bck.set_low();
        }
        carry = frame & 1 != 0;
        left = if left == 0xaaaa { 0x5555 } else { 0xaaaa };
    }
}
