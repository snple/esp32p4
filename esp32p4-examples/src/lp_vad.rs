//! Feeds the LP I2S with silence and tones, and prints what the VAD made of it.
//!
//! The detector has no input of its own: it judges whatever the LP I2S has just
//! received. This example plays four phases of audio into the receiver through
//! the board's shorted pads — silence, a tone in the upper half of each word,
//! the same tone in the lower half, silence again — and the LP image reports
//! per phase how many frames the detector judged, how many passed its energy
//! gate and how many it called speech.
//!
//! The middle two phases exist to answer a question the manual leaves open: the
//! receiver packs the left channel high and the right channel low (measured in
//! `lp_i2s`), and the detector consumes 16-bit samples. Which half does it take,
//! both, or the average?
//!
//! ```text
//! cargo run --release --bin lp_vad
//! ```
//!
//! Measured on the ESP32-P4 v3.2 board:
//!
//! ```text
//! hiss      :  23 frames,  18 over the energy gate,   0 called speech
//! 1 kHz tone:  24 frames,  24 over the energy gate,  23 called speech
//! hiss again:  24 frames,  24 over the energy gate,   7 called speech
//! syllables :  24 frames,  24 over the energy gate,  21 called speech
//! judged 95 frames over 6144 words: 64 words per frame
//! hears the tone true, the syllables true; hiss stays quiet true, state falls back true
//! verdict: ok
//! ```
//!
//! The frame counter is the interesting number: 64 words per event means the
//! detector consumes 128 samples per call, half the manual's 256-sample frame.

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

const LP_VAD: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_vad.elf"));

/// Pads the master drives; the LP image reads their shorted partners.
const BCK_PIN: u32 = 4;
const WS_PIN: u32 = 7;
const SD_PIN: u32 = 14;

/// Half a bit clock period. 4 µs puts BCK at 125 kHz, so a 32-bit stereo word
/// takes 128 µs and delivers two samples at 8 kHz — the rate the detector's
/// algorithm assumes.
const HALF_PERIOD_US: u32 = 4;
/// Words per phase: a dozen of the detector's frames.
const WORDS_PER_PHASE: u32 = 1_536;
/// Amplitude of the tone, a quarter of full scale.
const TONE: u16 = 0x2000;
/// How long to wait for the LP image, in 10 µs steps.
const WAIT_STEPS: u32 = 2_000_000;
/// Phases, matching the LP image's slot map.
const PHASES: usize = 4;
/// `cmd` value that asks the LP image for a phase's last-frame snapshot.
const SNAPSHOT_REQUEST: u32 = 100;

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
    if let Err(error) = lp.load_elf(LP_VAD) {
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

    // The image arms the receiver before it raises the heartbeat; until then
    // the bus would be talking to a block that is not listening.
    let mut steps = 0;
    while shared.heartbeat() < 1 && steps < WAIT_STEPS {
        steps += 1;
        delay::delay_us(10);
    }
    delay::delay_ms(1);

    let start_instant = delay::micros();
    for phase in 0..PHASES as u32 {
        shared.set_cmd(phase);
        play(&mut sd, &mut ws, &mut bck, phase);
    }
    shared.set_cmd(PHASES as u32);
    let played_us = delay::micros() - start_instant;

    let mut steps = 0;
    while shared.heartbeat() < 2 && steps < WAIT_STEPS {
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
        "{WORDS_PER_PHASE} words per phase, {played_us} us total"
    );
    let names = ["hiss", "1 kHz tone", "hiss again", "syllables"];
    let mut rows = [[0u32; 2]; PHASES];
    let mut speech = [0u32; PHASES];
    for phase in 0..PHASES {
        rows[phase] = [shared.slot(phase * 2), shared.slot(phase * 2 + 1)];
        speech[phase] = snapshot(&shared, phase as u32);
        let _ = writeln!(
            serial,
            "{:10}: {:3} frames, {:3} over the energy gate, {:3} called speech",
            names[phase], rows[phase][0], rows[phase][1], speech[phase]
        );
    }

    let judged: u32 = rows.iter().map(|row| row[0]).sum();
    let words_per_frame = (WORDS_PER_PHASE * PHASES as u32) / judged.max(1);
    let _ = writeln!(
        serial,
        "judged {judged} frames over {} words: {words_per_frame} words per frame",
        WORDS_PER_PHASE * PHASES as u32
    );

    let quiet = speech[0] <= 1;
    let hears_tone = speech[1] + 2 >= rows[1][0];
    let falls_back = speech[2] * 2 < rows[2][0];
    let hears_syllables = speech[3] * 2 >= rows[3][0];
    let _ = writeln!(
        serial,
        "hears the tone {hears_tone}, the syllables {hears_syllables}; hiss stays quiet {quiet}, state falls back {falls_back}"
    );
    let ok = quiet && hears_tone && falls_back && hears_syllables && words_per_frame == 64;
    let _ = writeln!(serial, "verdict: {}", if ok { "ok" } else { "FAILED" });

    loop {
        delay::delay_ms(1_000);
    }
}

/// Asks the LP image how many frames of one phase it called speech.
fn snapshot(shared: &esp32p4_lp::abi::LpShared, phase: u32) -> u32 {
    // Each request is answered once; a phase is only ever asked for here.
    shared.set_cmd(SNAPSHOT_REQUEST + phase);
    let mut steps = 0;
    while shared.heartbeat() < 10 + phase && steps < WAIT_STEPS {
        steps += 1;
        delay::delay_us(10);
    }
    shared.slot(12)
}

/// Plays one phase: `WORDS_PER_PHASE` words of that phase's waveform.
fn play(
    sd: &mut esp32p4_hal::gpio::Pin<SD_PIN>,
    ws: &mut esp32p4_hal::gpio::Pin<WS_PIN>,
    bck: &mut esp32p4_hal::gpio::Pin<BCK_PIN>,
    phase: u32,
) {
    let mut noise = 0x1234_5678u32;
    for index in 0..WORDS_PER_PHASE {
        // Two samples per word: the left channel high, the right one low.
        let mut halves = [0u16; 2];
        for (slot, sample) in halves.iter_mut().enumerate() {
            let position = index * 2 + slot as u32;
            // A 1 kHz square wave at 8 kHz: four samples each way.
            let tone = if (position / 4).is_multiple_of(2) {
                TONE
            } else {
                TONE.wrapping_neg()
            };
            // Syllables: 1024 samples on, 1024 off — four a second.
            let syllable = (position / 1_024).is_multiple_of(2);
            // A faint hiss, so the noise model has something to learn.
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let hiss = (noise & 0x3f) as u16 + 1;
            *sample = match (phase, slot) {
                (1, 0) | (3, 0) => {
                    if phase == 1 || syllable {
                        tone
                    } else {
                        hiss
                    }
                }
                _ => hiss,
            };
        }
        let word = (u32::from(halves[0]) << 16) | u32::from(halves[1]);
        // Word select follows the most significant bit: sixteen cells low for
        // the left channel, sixteen high for the right.
        for cell in 0..32u32 {
            if cell < 16 {
                ws.set_low();
            } else {
                ws.set_high();
            }
            if (word >> (31 - cell)) & 1 != 0 {
                sd.set_high();
            } else {
                sd.set_low();
            }
            delay::delay_us(HALF_PERIOD_US);
            bck.set_high();
            delay::delay_us(HALF_PERIOD_US);
            bck.set_low();
        }
    }
}
