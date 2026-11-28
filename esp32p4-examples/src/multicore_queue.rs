//! Passes a million words between the two HP cores through a ring buffer.
//!
//! The ring is published with `Release`/`Acquire` and nothing else: the payload
//! is written with plain, non-atomic stores and read back the same way. That
//! only works if both cores see one L1 data cache, which is the assumption the
//! whole inter-core story rests on — the chip has one `L1CACHE_D` clock gate and
//! two `L1CACHE_I0/I1` ones, and [`multicore::Mutex`] already relies on it, but
//! a pass here is the cheap proof:
//!
//! - if the data cache were per core, the consumer would read stale slots and
//!   the value check would fail;
//! - if `Release`/`Acquire` did not order the payload against the index, the
//!   consumer would occasionally see a slot from the previous lap, which the
//!   alternating pattern also catches.
//!
//! Every message carries its sequence number, so a single stale, duplicated or
//! dropped slot shows up as a `FAIL` with the position and both values. The
//! throughput line is the round trip the ring actually sustains.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use esp32p4_hal::delay;
use esp32p4_hal::main;
use esp32p4_hal::multicore::{Multicore, Queue, Stack};
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Messages to pass. One lap of the ring is `SLOTS`.
const COUNT: u32 = 1_000_000;
/// Slots in the ring. Small on purpose: the payload wraps around often, so a
/// stale read has to be caught by the value check rather than hidden by a large
/// buffer.
const SLOTS: usize = 64;

static RING: Queue<u32, SLOTS> = Queue::new();
static CONSUMER_DONE: AtomicBool = AtomicBool::new(false);
static CONSUMER_COUNT: AtomicU32 = AtomicU32::new(0);
static CONSUMER_FIRST_BAD: AtomicU32 = AtomicU32::new(0);
static CONSUMER_BAD_VALUE: AtomicU32 = AtomicU32::new(0);
static CONSUMER_BAD_COUNT: AtomicU32 = AtomicU32::new(0);

static CONSUMER_STACK: Stack<8192> = Stack::new();

/// Core 1: take `COUNT` messages, checking each against its position.
fn consumer() -> ! {
    let mut expected = 1u32;
    let mut bad = 0u32;
    while expected <= COUNT {
        match RING.pop() {
            Some(value) => {
                if value != expected {
                    if bad == 0 {
                        CONSUMER_FIRST_BAD.store(expected, Ordering::Relaxed);
                        CONSUMER_BAD_VALUE.store(value, Ordering::Relaxed);
                    }
                    bad += 1;
                }
                expected += 1;
            }
            None => core::hint::spin_loop(),
        }
    }
    CONSUMER_BAD_COUNT.store(bad, Ordering::Relaxed);
    CONSUMER_COUNT.store(COUNT, Ordering::Relaxed);
    CONSUMER_DONE.store(true, Ordering::Release);
    loop {
        core::hint::spin_loop();
    }
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);

    let mut mc = Multicore::init(dp.LP_SYS, dp.HP_SYS, dp.PMU, dp.HP_SYS_CLKRST);
    // SAFETY: `CONSUMER_STACK` is a static nothing else touches, and
    // `consumer` never returns.
    unsafe { mc.launch_core1(consumer, &CONSUMER_STACK) };
    defmt::info!(
        "core 1 up, passing {=u32} words through {=usize} slots",
        COUNT,
        SLOTS
    );

    let start = delay::micros();
    let mut produced = 0u32;
    while !CONSUMER_DONE.load(Ordering::Acquire) {
        if RING.push(produced + 1).is_ok() {
            produced += 1;
        }
        // Rare enough not to disturb the throughput number, frequent enough to
        // keep the board flashable while this runs.
        if produced & 0xffff == 0 && mc.poll_reset_assist(&serial) {
            defmt::warn!("host asked for a reset; core 1 parked, reset can land");
            loop {
                core::hint::spin_loop();
            }
        }
    }
    let elapsed = delay::micros() - start;

    let consumed = CONSUMER_COUNT.load(Ordering::Relaxed);
    let bad = CONSUMER_BAD_COUNT.load(Ordering::Relaxed);
    let ok = consumed == COUNT && bad == 0;
    defmt::info!(
        "{=u32}/{} words, {=u32} bad ({=u32} first: expected {=u32}, got {=u32}), {=u64} us",
        consumed,
        COUNT,
        bad,
        CONSUMER_FIRST_BAD.load(Ordering::Relaxed),
        CONSUMER_FIRST_BAD.load(Ordering::Relaxed),
        CONSUMER_BAD_VALUE.load(Ordering::Relaxed),
        elapsed
    );
    if ok {
        defmt::info!(
            "words: ok, {=u64} ns per word",
            elapsed * 1_000 / COUNT as u64
        );
    } else {
        defmt::error!("words: FAIL");
    }

    loop {
        for _ in 0..100 {
            delay::delay_ms(10);
            if mc.poll_reset_assist(&serial) {
                defmt::warn!("host asked for a reset; core 1 parked, reset can land");
                loop {
                    core::hint::spin_loop();
                }
            }
        }
    }
}
