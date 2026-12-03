//! Runs the VAD over what the HP side plays into the LP I2S.
//!
//! The HP image plays four phases of audio through the shorted pads and marks
//! each one by writing its index into `cmd`; this image counts, per phase, what
//! the detector said about every frame it judged:
//!
//! | Phase | What the HP side sends |
//! |-------|------------------------|
//! | 0 | a faint hiss — the noise floor the detector learns |
//! | 1 | a loud 1 kHz tone in the left channel (the word's upper half) |
//! | 2 | the hiss again, to watch the state machine fall back |
//! | 3 | the same tone chopped into syllables, so it is not stationary
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | `phase * 2 + 0` | frames judged in that phase |
//! | `phase * 2 + 1` | frames that passed the energy gate |
//!
//! The rest is handed over on request: the HP side writes `cmd = 100 + phase`
//! and the phase's last-frame snapshot lands in slots 12-16 (frames called
//! speech, energy >> 16, threshold >> 16, noise_std >> 8,
//! `speech_count | silent_count << 8`), acknowledged by `heartbeat = 10 + phase`.

#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::i2s::{ClockSource, LpI2s, Standard};
use esp32p4_lp::lp::vad::{Config, Vad};

/// Pads the HP image drives through the shorted pairs: GPIO4/5, GPIO7/8 and
/// GPIO14/15 carry BCK, WS and SD.
const BCK_PIN: u8 = 5;
const WS_PIN: u8 = 8;
const SD_PIN: u8 = 15;

/// Phases the HP side plays; `cmd` counts up to this value when it is done.
const PHASES: usize = 4;
/// `cmd` value that asks for a phase's last-frame snapshot.
const SNAPSHOT_REQUEST: u32 = 100;

/// Spin budget. The HP side owns the timing, so this only guards against a bus
/// that never starts.
const SPIN_LIMIT: u32 = 400_000_000;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    let i2s = LpI2s::slave(BCK_PIN, WS_PIN, SD_PIN, Standard::MsbAligned);
    i2s.set_clock(ClockSource::LpPeri, 2);
    // One "memory full" per ring instead of four. It does not change how often
    // the detector is handed a window (that is fixed at 64 words), it only
    // keeps the threshold interrupt quiet.
    i2s.set_memory_threshold(esp32p4_lp::lp::i2s::MEMORY_WORDS - 1);

    // Shorter than the manual's 100-200 initial frames on purpose: the test
    // wants the detector judging quickly, and the hangovers are tightened so
    // the state machine moves inside the frames each phase has.
    let vad = Vad::new(Config {
        init_frames: 4,
        min_energy: 40,
        skip_band_energy: true,
        hangover_speech: 2,
        hangover_silent: 4,
        min_speech_count: 2,
        max_speech_count: 100,
    });
    vad.enable();
    i2s.start();
    shared.set_heartbeat(1);

    let mut counts = [[0u32; 2]; PHASES];
    let mut speech = [0u32; PHASES];
    let mut last = [[0u32; 4]; PHASES];
    let mut pending = false;
    let mut spins = 0u32;
    loop {
        // The bus stops when the last phase is done, so the phase marker has to
        // be checked on every pass rather than on the next frame.
        let phase = shared.cmd() as usize;
        if phase >= PHASES {
            break;
        }
        // The done flag is a level: it stays up until it is cleared and comes
        // back with the next frame, so counting rising edges is the only way to
        // know how many frames the detector really did.
        let done = vad.frame_done();
        if done && !pending {
            pending = true;
            vad.clear_frame_done();
            let state = vad.state();
            let energy = state.energy >> 16;
            let row = &mut counts[phase];
            row[0] += 1;
            if state.energy_enough {
                row[1] += 1;
            }
            if state.active {
                speech[phase] += 1;
            }
            last[phase] = [
                energy as u32,
                state.threshold >> 16,
                state.noise_std >> 8,
                u32::from(state.speech_count) | (u32::from(state.silent_count) << 8),
            ];
        } else if !done {
            pending = false;
        }
        spins += 1;
        if spins > SPIN_LIMIT {
            break;
        }
    }

    i2s.stop();
    for (phase, row) in counts.iter().enumerate() {
        for (index, value) in row.iter().enumerate() {
            shared.set_slot(phase * 2 + index, *value);
        }
    }
    shared.set_heartbeat(2);

    // Serve the snapshot requests; the HP side asks for one phase at a time.
    let mut served = [false; PHASES];
    loop {
        let request = shared.cmd().wrapping_sub(SNAPSHOT_REQUEST) as usize;
        if request < PHASES && !served[request] {
            served[request] = true;
            shared.set_slot(12, speech[request]);
            for (index, value) in last[request].iter().enumerate() {
                shared.set_slot(13 + index, *value);
            }
            shared.set_heartbeat(10 + request as u32);
        }
        core::hint::spin_loop();
    }
}
