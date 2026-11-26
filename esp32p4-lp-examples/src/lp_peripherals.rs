//! Exercises the LP peripheral drivers from the LP core alone.
//!
//! Every check writes a number into a shared-window slot and the HP side prints
//! it; a slot of `0` means the check failed, a non-zero value is the measured
//! result. Nothing is wired: the UART loops back through one pad, the GPIO
//! interrupt is raised by driving the pin it watches, and the I2C result is the
//! count of addresses that answered (zero on an empty bus).
//!
//! Slot map:
//!
//! | Slot | Meaning |
//! |------|---------|
//! | 0 | GPIO: `1` when the pad read back high after driving it high |
//! | 1 | GPIO: times polling `LP_GPIO_STATUS` found the pin's bit raised |
//! | 2 | GPIO interrupt: edges counted by the handler |
//! | 3 | UART: byte received on the internal loop-back, `0x100` when nothing arrived |
//! | 4 | I2C: `1` NACK, `2` other error, `3` acknowledged |
//! | 5 | LP timer: comparator matches counted |
//! | 6 | LP watchdog: stage 0 interrupts counted |
//! | 16 | UART through GPIO14/15 on the IO MUX direct route |
//! | 17 | I2C idle levels, bit 0 = SCL, bit 1 = SDA |
//! | 18 | LP timer comparator flags (`LP_INT_RAW`) |
//! | 19 | I2C `CONF_UPGATE` still set after configuration |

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
/// UART pair for both routes: TXD on GPIO14, RXD on GPIO15. The IO MUX direct
/// function and the matrix are exercised separately, and both need the two
/// pads wired together.
const UART_TX_PIN: u8 = 14;
const UART_RX_PIN: u8 = 15;
const I2C_SCL_PIN: u8 = 3;
const I2C_SDA_PIN: u8 = 4;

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
    let wdt = LpWdt::new(1);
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
    let (uart_internal, uart_pad, uart_status) = check_uart();
    shared.set_slot(3, uart_internal);
    shared.set_slot(8, uart_pad);
    shared.set_slot(9, uart_status);
    shared.set_heartbeat(3);
    let (i2c_result, i2c_raw, i2c_idle, i2c_upgate) = check_i2c();
    shared.set_slot(4, i2c_result);
    shared.set_slot(10, i2c_raw);
    shared.set_slot(17, i2c_idle);
    shared.set_slot(19, i2c_upgate);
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
    let uart = unsafe { &*esp32p4_lp::esp32p4_pac::LP_UART::PTR };
    shared.set_slot(12, uart.conf0_sync.read_bits());
    shared.set_slot(13, uart.conf1.read_bits());
    shared.set_slot(14, uart.clkdiv_sync.read_bits());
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

/// Sends one byte inside the peripheral and one over the matrix.
///
/// `(internal_loopback_byte, pad_loopback_byte, status)`.
fn check_uart() -> (u32, u32, u32) {
    let mut uart = LpUart::new(UART_TX_PIN, UART_RX_PIN);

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

    uart.write(&[0xa5]);
    uart.flush();
    let status = uart.status_raw();
    let mut received = [0u8; 1];
    let external = if uart.read(&mut received) == 1 {
        u32::from(received[0])
    } else {
        0x100
    };

    (internal, external, status)
}

/// Loops the UART back through GPIO14/GPIO15 on the IO MUX direct route.
fn check_uart_direct() -> u32 {
    let mut uart = LpUart::new_direct();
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

/// Probes one address: an empty bus must NACK it without timing out.
///
/// `(result, raw interrupt flags)`.
fn check_i2c() -> (u32, u32, u32, u32) {
    let mut i2c = LpI2c::new(I2C_SCL_PIN, I2C_SDA_PIN, 100_000);
    // After `new`, so the pads and the pull-ups are in place.
    let idle = i2c_idle_level();
    let upgate = i2c.conf_upgate();
    let result = match i2c.write(0x50, &[]) {
        Err(I2cError::Nack) => 1,
        Err(_) => 2,
        Ok(()) => 3,
    };
    (result, i2c.raw_interrupts(), idle, u32::from(upgate))
}

/// Counts comparator 0 matches after arming it.
///
/// `(ticks, counter advance during the wait)`; a delta of 0 means the counter
/// itself is not running.
fn check_timer() -> (u32, u32, u32) {
    interrupt::register(TIMER_IRQ, on_timer);
    let timer = LpTimer::new();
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
    let wdt = LpWdt::new(64);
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
