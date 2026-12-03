//! Exercises the LP peripheral drivers from the LP core alone.
//!
//! Every check writes a number into a shared-window slot and the HP side prints
//! it; a slot of `0` means the check failed, a non-zero value is the measured
//! result. The UART loops back through one shorted pad pair, the GPIO interrupt
//! is raised by driving the pin it watches, and the I2C check talks to an
//! `I2C1` slave the HP side leaves at `0x50`: SCL runs over the GPIO14–GPIO15
//! pair, SDA over GPIO6–GPIO7.
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | 0 | GPIO: `1` when the pad read back high after driving it high |
//! | 1 | GPIO: times polling `LP_GPIO_STATUS` found the pin's bit raised |
//! | 2 | GPIO interrupt: edges counted by the handler |
//! | 3 | UART: byte echoed through `CONF0.LOOPBACK`, `0x100` when nothing arrived |
//! | 4 | I2C: `1` NACK, `2` other error, `3` write and read matched, `4` read mismatched |
//! | 7 | I2C: byte read back from the HP slave |
//! | 13 | I2C: `1` when probing an absent address returned NACK |
//! | — | heartbeat `3` gates the UART checks until the HP side has read the slave FIFO (`arg0`) |
//! | 5 | LP timer: comparator matches counted |
//! | 6 | LP watchdog: stage 0 interrupts counted |
//! | 16 | UART through GPIO14/15 on the IO MUX direct route |
//! | 17 | I2C idle levels, bit 0 = SCL, bit 1 = SDA |
//! | 18 | LP timer comparator flags (`LP_INT_RAW`) |
//! | 19 | I2C `CONF_UPGATE` still set after configuration |
//! | 12 | UART over the matrix: byte 0, byte 1, then the byte count |
//! | 9 | UART interrupt flags (`INT_RAW`): frame/parity/overflow |

#![no_std]
#![no_main]

use core::sync::atomic::{AtomicU32, Ordering};

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::lp::gpio::{self, Event, LpPin, Pull};
use esp32p4_lp::lp::i2c::{Error as I2cError, LpI2c};
use esp32p4_lp::lp::interrupt::{self, GPIO as GPIO_IRQ, TIMER as TIMER_IRQ, WDT as WDT_IRQ};
use esp32p4_lp::lp::timer::LpTimer;
use esp32p4_lp::lp::uart::LpUart;
use esp32p4_lp::lp::wdt::LpWdt;

/// Single pad used for both GPIO read-back and the edge interrupt.
const GPIO_PIN: u8 = 5;
/// Matrix UART pair: TXD on GPIO6, RXD on GPIO7, wired together on the board.
const UART_TX_PIN: u8 = 6;
const UART_RX_PIN: u8 = 7;
/// IO MUX direct pair: GPIO14 is `LP_UART_TXD_PAD`, GPIO15 `LP_UART_RXD_PAD`,
/// wired together on the board.
const UART_DIRECT_TX_PIN: u8 = 14;
const UART_DIRECT_RX_PIN: u8 = 15;
/// SCL is the GPIO14–GPIO15 shorted pair, SDA the GPIO6–GPIO7 pair; the HP
/// side answers as an `I2C1` slave on GPIO14/GPIO6.
const I2C_SCL_PIN: u8 = 15;
const I2C_SDA_PIN: u8 = 7;

static GPIO_EDGES: AtomicU32 = AtomicU32::new(0);
static TIMER_TICKS: AtomicU32 = AtomicU32::new(0);
static WDT_FIRES: AtomicU32 = AtomicU32::new(0);

fn on_gpio() {
    gpio::clear_interrupt(GPIO_PIN);
    GPIO_EDGES.fetch_add(1, Ordering::Relaxed);
}

/// Period of the timer tick, in LP slow-clock counts.
const TIMER_PERIOD: u64 = 500;

fn on_timer() {
    // A comparator fires once; a periodic tick has to re-arm from the handler.
    let timer = LpTimer::handle();
    timer.clear_interrupt();
    timer.alarm_in(TIMER_PERIOD);
    TIMER_TICKS.fetch_add(1, Ordering::Relaxed);
}

fn on_wdt() {
    let wdt = LpWdt::init(1);
    wdt.clear_interrupt();
    WDT_FIRES.fetch_add(1, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();

    // Each slot is published as soon as it is measured and the heartbeat
    // counts the checks, so a stuck check shows up as a heartbeat that stops.
    shared.set_slot(0, check_gpio());
    shared.set_heartbeat(1);
    let (status_seen, irq_edges) = check_gpio_interrupt();
    shared.set_slot(1, status_seen);
    shared.set_slot(2, irq_edges);
    shared.set_heartbeat(2);
    // I2C runs before the UART checks: those take over GPIO6/7 and GPIO14/15,
    // which are the wires the HP slave answers on.
    let (i2c_result, i2c_raw, i2c_idle, i2c_upgate, i2c_nack, i2c_byte) = check_i2c();
    shared.set_slot(4, i2c_result);
    shared.set_slot(10, i2c_raw);
    shared.set_slot(17, i2c_idle);
    shared.set_slot(19, i2c_upgate);
    shared.set_slot(13, i2c_nack);
    shared.set_slot(7, i2c_byte);
    shared.set_heartbeat(3);
    // The UART checks below take over GPIO6/7 and GPIO14/15, which are the
    // wires the HP slave sits on. Wait until the HP side has drained the byte
    // this core wrote before touching them.
    while shared.arg0() == 0 {
        core::hint::spin_loop();
    }
    let (uart_internal, uart_txd, uart_pad_loop, uart_status) = check_uart();
    shared.set_slot(3, uart_internal);
    shared.set_slot(8, uart_txd);
    shared.set_slot(12, uart_pad_loop);
    shared.set_slot(9, uart_status);
    shared.set_heartbeat(4);
    shared.set_slot(16, check_uart_direct());
    shared.set_heartbeat(7);
    let (timer_ticks, timer_delta, timer_flags) = check_timer();
    shared.set_slot(5, timer_ticks);
    shared.set_slot(11, timer_delta);
    shared.set_slot(18, timer_flags);
    shared.set_heartbeat(5);
    shared.set_slot(6, check_wdt());
    shared.set_heartbeat(6);

    // Register read-back: tells a driver bug apart from a write the hardware
    // never took.
    // SAFETY: fixed MMIO blocks, and this image owns the LP peripherals.
    let peri = unsafe { &*esp32p4_lp::esp32p4_pac::LP_PERI::PTR };
    shared.set_slot(15, peri.clk_en.read_bits());

    // Tell the HP side every slot is filled.
    shared.set_result(1);

    loop {
        core::hint::spin_loop();
    }
}

/// Drives a pin high and reads the pad back.
fn check_gpio() -> u32 {
    let mut output = LpPin::<esp32p4_lp::lp::gpio::Output>::new(GPIO_PIN);
    let input = LpPin::<esp32p4_lp::lp::gpio::Input>::new(GPIO_PIN, Pull::Floating);

    output.set_high();
    let high = input.is_high();
    output.set_low();
    let low = !input.is_high();

    u32::from(high && low)
}

/// Drives the pin it watches and reports how the hardware reacted.
///
/// `(status_bits_seen, irq_edges)`: the first is how many times polling
/// `LP_GPIO_STATUS` found a raised bit, the second how many edges reached the
/// interrupt handler. They separate "the pad never produced an event" from
/// "the event never reached the core".
fn check_gpio_interrupt() -> (u32, u32) {
    interrupt::register(GPIO_IRQ, on_gpio);

    let mut output = LpPin::<esp32p4_lp::lp::gpio::Output>::new(GPIO_PIN);
    let mut input = LpPin::<esp32p4_lp::lp::gpio::Input>::new(GPIO_PIN, Pull::Floating);
    output.set_low();
    input.set_event(Event::AnyEdge);
    interrupt::enable(GPIO_IRQ);
    interrupt::enable_global();

    let mut seen = 0u32;
    for _ in 0..4 {
        output.set_high();
        esp32p4_lp::lp::clock::spin(2_000);
        if gpio::interrupt_status() & (1 << GPIO_PIN) != 0 {
            seen += 1;
        }
        gpio::clear_interrupt(GPIO_PIN);
        output.set_low();
        esp32p4_lp::lp::clock::spin(2_000);
        if gpio::interrupt_status() & (1 << GPIO_PIN) != 0 {
            seen += 1;
        }
        gpio::clear_interrupt(GPIO_PIN);
    }

    interrupt::disable_global();
    interrupt::disable(GPIO_IRQ);
    (seen, GPIO_EDGES.load(Ordering::Relaxed))
}

/// Exercises the UART without any external wiring.
///
/// `(internal, txd_levels, matrix, flags)`:
///
/// - `internal` is a byte echoed through `CONF0.LOOPBACK`, which proves the
///   transmit and receive paths inside the peripheral;
/// - `txd_levels` bit 0/1 are "TXD idles high" and "TXD went low on a `0x00`",
///   read back through the pin's own input path, so they prove the matrix
///   really drives the pad; bit 2/3 are the same on the pad the installed wire
///   should reach;
/// - `matrix` is byte 0, byte 1 and the count of a three-byte frame sent on TXD
///   and read back on RXD through the matrix, which needs GPIO6 wired to
///   GPIO7;
/// - `flags` is `INT_RAW`, so a frame or overflow error is visible.
fn check_uart() -> (u32, u32, u32, u32) {
    let mut uart = LpUart::init(UART_TX_PIN, UART_RX_PIN);
    // 1200 baud: one bit is 33k LP cycles, so a spin loop can watch the line.
    uart.set_baudrate(1_200);

    uart.clear_rx();
    uart.set_loopback(true);
    uart.write(&[0x5a]);
    uart.flush();
    let mut received = [0u8; 1];
    let internal = if uart.read(&mut received) == 1 {
        u32::from(received[0])
    } else {
        0x100
    };
    uart.set_loopback(false);
    // With TXD and RXD wired together the port hears its own transmission, so
    // every step has to start from an empty receive FIFO.
    uart.clear_rx();

    // Watch both pads while a `0x00` frame goes out: bit 0/1 are TXD idling
    // high and going low, bit 2/3 the same on the pad the wire should reach.
    gpio::route_input_pad(UART_TX_PIN, Pull::Floating);
    let txd = LpPin::<esp32p4_lp::lp::gpio::Input>::new(UART_TX_PIN, Pull::Floating);
    let rxd = LpPin::<esp32p4_lp::lp::gpio::Input>::new(UART_RX_PIN, Pull::Floating);
    let idle_high = txd.is_high();
    let peer_high = rxd.is_high();
    uart.write(&[0x00]);
    let mut low_seen = false;
    let mut peer_low_seen = false;
    for _ in 0..200_000 {
        low_seen |= !txd.is_high();
        peer_low_seen |= !rxd.is_high();
        if low_seen && peer_low_seen {
            break;
        }
    }
    uart.flush();
    let txd_levels = u32::from(idle_high)
        | (u32::from(low_seen) << 1)
        | (u32::from(peer_high) << 2)
        | (u32::from(peer_low_seen) << 3);

    // Three bytes, so a mis-framed or repeated byte is visible in the result.
    uart.clear_rx();
    uart.write(&[0x11, 0x22, 0x33]);
    uart.flush();
    // At 1200 baud one byte takes ~8 ms, so wait for the whole frame rather
    // than draining after the first byte arrives.
    let mut spins = 0u32;
    while uart.buffered() < 3 && spins < 4_000_000 {
        spins += 1;
    }
    let mut received = [0u8; 8];
    let count = uart.read_available(&mut received);
    let flags = uart.interrupt_flags();
    // Byte 0, byte 1, then the count.
    let matrix =
        u32::from(received[0]) | (u32::from(received[1]) << 8) | ((count as u32 & 0xff) << 16);

    (internal, txd_levels, matrix, flags)
}

/// Loops the UART back through GPIO14/GPIO15 on the IO MUX direct route.
fn check_uart_direct() -> u32 {
    let mut uart = LpUart::init_direct(UART_DIRECT_TX_PIN, UART_DIRECT_RX_PIN);
    uart.write(&[0x3c]);
    uart.flush();
    let mut received = [0u8; 1];
    if uart.read(&mut received) == 1 {
        u32::from(received[0])
    } else {
        0x100
    }
}

/// The SCL/SDA levels with nothing driving them: bit 0 = SCL, bit 1 = SDA.
fn i2c_idle_level() -> u32 {
    let pins = gpio::input_level();
    let scl = (pins >> I2C_SCL_PIN) & 1;
    let sda = (pins >> I2C_SDA_PIN) & 1;
    scl | (sda << 1)
}

/// Talks to the HP slave left at `0x50`, and probes an absent address.
///
/// `(result, raw interrupt flags, idle levels, CONF_UPGATE, nack seen, byte)`.
fn check_i2c() -> (u32, u32, u32, u32, u32, u32) {
    let mut i2c = LpI2c::init(I2C_SCL_PIN, I2C_SDA_PIN, 100_000);
    // After `new`, so the pads and the pull-ups are in place.
    let idle = i2c_idle_level();
    let upgate = i2c.conf_upgate();
    // Nothing answers at 0x51, so the controller has to report a NACK and
    // release the bus.
    let nack = u32::from(matches!(i2c.write(0x51, &[]), Err(I2cError::Nack)));

    // Read first, then write: the HP side drains the slave's receive FIFO
    // right after this, and a later read transaction may reset it.
    let mut byte = [0u8; 1];
    let read = i2c.read(0x50, &mut byte);
    let write = i2c.write(0x50, &[0x5a]);
    let result = match (write, read) {
        (Ok(()), Ok(())) if byte[0] == 0xa5 => 3,
        (Ok(()), Ok(())) => 4,
        (Err(I2cError::Nack), _) | (_, Err(I2cError::Nack)) => 1,
        _ => 2,
    };
    (
        result,
        i2c.raw_interrupts(),
        idle,
        u32::from(upgate),
        nack,
        u32::from(byte[0]),
    )
}

/// Counts comparator 0 matches after arming it.
///
/// `(ticks, counter advance during the wait)`; a delta of 0 means the counter
/// itself is not running.
fn check_timer() -> (u32, u32, u32) {
    interrupt::register(TIMER_IRQ, on_timer);
    let timer = LpTimer::init();
    let before = timer.now();
    timer.alarm_in(TIMER_PERIOD);
    interrupt::enable(TIMER_IRQ);
    interrupt::enable_global();

    for _ in 0..2_000_000 {
        if TIMER_TICKS.load(Ordering::Relaxed) >= 3 {
            break;
        }
        core::hint::spin_loop();
    }

    interrupt::disable_global();
    interrupt::disable(TIMER_IRQ);
    timer.disarm();
    let delta = timer.now().wrapping_sub(before) as u32;
    (
        TIMER_TICKS.load(Ordering::Relaxed),
        delta,
        timer.word_interrupts(),
    )
}

/// Feeds the watchdog twice, then lets stage 0 fire.
fn check_wdt() -> u32 {
    interrupt::register(WDT_IRQ, on_wdt);
    let wdt = LpWdt::init(64);
    interrupt::enable(WDT_IRQ);
    interrupt::enable_global();

    for _ in 0..2 {
        wdt.feed();
        esp32p4_lp::lp::clock::spin(20_000);
    }

    for _ in 0..2_000_000 {
        if WDT_FIRES.load(Ordering::Relaxed) >= 1 {
            break;
        }
        core::hint::spin_loop();
    }

    interrupt::disable_global();
    interrupt::disable(WDT_IRQ);
    wdt.disable();
    WDT_FIRES.load(Ordering::Relaxed)
}
