//! PSRAM read-timing calibration.
//!
//! The PSRAM die is source-synchronous: it returns a DQS strobe together with
//! the data, and the controller samples the data on a delayed copy of that
//! strobe. How much delay a given die and board need varies, so ESP-IDF sweeps
//! the DQS phase and the per-pin delay lines at boot and keeps the middle of
//! the widest window. The power-on default (everything zero) happens to work on
//! some boards; on others the sampling point sits at the edge of the window and
//! the controller drops a 16-byte burst every few transfers.
//!
//! The pattern, the candidate phases and the sweep order are ESP-IDF's
//! (`mspi_timing_by_dqs.c`): phase first, then the delay line with the chosen
//! phase held, 100 clean reads per delay-line configuration.

use super::{Error, mspi, pads};

/// Where the reference pattern is written, in PSRAM physical address space.
const TEST_ADDR: u32 = 0x80;
/// Bytes of reference data; one `direct_transaction` moves at most 64.
const TEST_LEN: usize = 128;
/// Clean reads a delay-line configuration needs before it counts as working.
const DELAYLINE_READS: usize = 100;
/// Phase field values, 67.5°, 78.75°, 90° and 101.25°.
const PHASES: [u32; 4] = [0, 1, 2, 3];
/// Delay-line candidates: `(data, dqs)` from `(0, 15)` down to `(0, 0)` and
/// then on to `(15, 0)`, i.e. the data and strobe delays move in opposite
/// directions and the sampling point slides across the eye.
const DELAYLINE_CONFIGS: usize = 31;

const _: () = assert!(TEST_LEN.is_multiple_of(mspi::FIFO_MAX));

/// ESP-IDF's reference pattern (`s_test_data`).
const REFERENCE_WORDS: [u32; TEST_LEN / 4] = [
    0x7f786655, 0xa5ff005a, 0x3f3c33aa, 0xa5ff5a00, 0x1f1e9955, 0xa5005aff, 0x0f0fccaa, 0xa55a00ff,
    0x07876655, 0xffa55a00, 0x03c333aa, 0xff00a55a, 0x01e19955, 0xff005aa5, 0x00f0ccaa, 0xff5a00a5,
    0x80786655, 0x00a5ff5a, 0xc03c33aa, 0x00a55aff, 0xe01e9355, 0x00ff5aa5, 0xf00fccaa, 0x005affa5,
    0xf8876655, 0x5aa5ff00, 0xfcc333aa, 0x5affa500, 0xfee19955, 0x5a00a5ff, 0x11f0ccaa, 0x5a00ffa5,
];

/// The reference pattern as bytes; the wire order is irrelevant as long as the
/// same buffer is written and read.
const REFERENCE: [u8; TEST_LEN] = {
    let mut bytes = [0u8; TEST_LEN];
    let mut word = 0;
    while word < REFERENCE_WORDS.len() {
        let le = REFERENCE_WORDS[word].to_le_bytes();
        bytes[word * 4] = le[0];
        bytes[word * 4 + 1] = le[1];
        bytes[word * 4 + 2] = le[2];
        bytes[word * 4 + 3] = le[3];
        word += 1;
    }
    bytes
};

/// Buffers handed to the ROM must be word aligned, and so should be the ones
/// the engine reads.
#[repr(align(4))]
struct Aligned([u8; TEST_LEN]);

/// The window the sweep settled on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    /// DQS phase field value.
    pub phase: u32,
    /// Delay line of the data, clock and CS pads.
    pub data_delayline: u32,
    /// Delay line of the DQS pads.
    pub dqs_delayline: u32,
    /// Consecutive working phase points.
    pub phase_run: usize,
    /// Consecutive working delay-line configurations.
    pub delayline_run: usize,
}

/// Runs the calibration and programs the pads.
///
/// `read_dummy` and `write_dummy` are the dummy bits of a synchronous transfer
/// at the bus frequency in use (the cache controller programs `n - 1`, this
/// takes `n`).
///
/// Returns `None` when no delay-line configuration could read the reference
/// pattern back; the pads are then left at ESP-IDF's fallback (`phase 0`,
/// delay line 0) so the caller can still try to use the die.
pub(crate) fn run(is_hex: bool, read_dummy: u32, write_dummy: u32) -> Option<Window> {
    // ESP-IDF leaves variable latency off while it sweeps.
    mspi::disable_variable_dummy();
    let reference = Aligned(REFERENCE);
    write_pattern(&reference, write_dummy)?;

    let mut good = [false; PHASES.len()];
    for (index, &phase) in PHASES.iter().enumerate() {
        pads::set_phase(is_hex, phase);
        good[index] = read_matches(&reference, read_dummy).unwrap_or(false);
    }
    let (phase_run, phase_end) = longest_run(&good);
    // ESP-IDF takes the first point of the widest run for the phase and the
    // middle of the widest run for the delay line.
    // `phase_end + 1 - phase_run`, not `phase_end - phase_run + 1`: a run that
    // starts at index 0 makes the second form subtract one from zero.
    let phase_id = if phase_run == 0 {
        0
    } else {
        phase_end + 1 - phase_run
    };
    let phase = PHASES[phase_id];
    pads::set_phase(is_hex, phase);

    let mut good = [false; DELAYLINE_CONFIGS];
    let mut any_good = false;
    for (id, slot) in good.iter_mut().enumerate() {
        let (data, dqs) = delayline(id);
        pads::set_delayline(is_hex, data, dqs);
        let mut clean = true;
        for _ in 0..DELAYLINE_READS {
            if !read_matches(&reference, read_dummy).unwrap_or(false) {
                clean = false;
                break;
            }
        }
        *slot = clean;
        any_good |= clean;
    }
    let (delayline_run, delayline_end) = longest_run(&good);
    let delayline_id = if delayline_run <= 1 {
        0
    } else {
        delayline_end - delayline_run / 2
    };
    let (data_delayline, dqs_delayline) = delayline(delayline_id);
    pads::set_delayline(is_hex, data_delayline, dqs_delayline);

    if !any_good {
        pads::set_phase(is_hex, PHASES[0]);
        pads::set_delayline(is_hex, 0, 0);
        return None;
    }

    Some(Window {
        phase,
        data_delayline,
        dqs_delayline,
        phase_run,
        delayline_run,
    })
}

/// The `(data, dqs)` delay line of candidate `id`.
#[inline]
fn delayline(id: usize) -> (u32, u32) {
    if id <= 15 {
        (0, 15 - id as u32)
    } else {
        ((id - 15) as u32, 0)
    }
}

/// Length and last index of the longest run of `true`.
fn longest_run(points: &[bool]) -> (usize, usize) {
    let (mut best, mut best_end, mut current) = (0, 0, 0);
    for (index, good) in points.iter().enumerate() {
        if *good {
            current += 1;
            continue;
        }
        if current > best {
            best = current;
            best_end = index - 1;
        }
        current = 0;
    }
    if current > best {
        best = current;
        best_end = points.len() - 1;
    }
    (best, best_end)
}

/// Writes the reference pattern to the die through the direct controller.
fn write_pattern(reference: &Aligned, write_dummy: u32) -> Option<()> {
    for (index, chunk) in reference.0.chunks(mspi::FIFO_MAX).enumerate() {
        mspi::direct_transaction(
            mspi::CMD_SYNC_WRITE,
            TEST_ADDR + (index * mspi::FIFO_MAX) as u32,
            write_dummy,
            chunk,
            &mut [],
        )
        .ok()?;
    }
    Some(())
}

/// Reads the pattern back with the current phase and delay line.
fn read_matches(reference: &Aligned, read_dummy: u32) -> Result<bool, Error> {
    let mut read = Aligned([0; TEST_LEN]);
    for (index, chunk) in read.0.chunks_mut(mspi::FIFO_MAX).enumerate() {
        mspi::direct_transaction(
            mspi::CMD_SYNC_READ,
            TEST_ADDR + (index * mspi::FIFO_MAX) as u32,
            read_dummy,
            &[],
            chunk,
        )?;
    }
    Ok(read.0 == reference.0)
}
