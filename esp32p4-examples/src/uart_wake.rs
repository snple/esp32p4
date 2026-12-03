//! Light sleep ended by the UART's own edge counter.
//!
//! `UART_SLEEP_CONF2.ACTIVE_THRESHOLD` counts transitions on RXD and asks the PMU
//! for a wake once enough of them have arrived. The UART sits in `PD_TOP`, which
//! a deep sleep powers down, so this is a light-sleep wake source only.
//!
//! The edges come from the board's GPIO4–GPIO5 short: the LP core drives GPIO4
//! from the LP matrix while the HP core sleeps, and GPIO5 is an ordinary HP input
//! routed into `UART0_RXD` through the GPIO matrix. Driving the *same* pad from
//! the LP side and reading it on the HP side does not work — `LP_PAD_MUX_SEL`
//! takes the pad away from the HP GPIO input register — which is why the pair is
//! used instead of one pad.
//!
//! An RTC-timer wake is armed alongside, so a counter that never trips ends in a
//! report instead of a board that never comes back.
//!
//! ```text
//! cargo build --release --bin uart_wake
//! ```
//!
//! ```text
//! wired pad saw 48 edges in 13600 ticks; UART wake-up raw 0
//! light sleeping with 0x2100 armed
//! wake cause 0x100, slept 54431 ticks, UART wake-up raw 1, LP drove 325 edges
//! the UART's edge counter woke the core
//! ```
//!
//! Two register details cost a round of debugging and are easy to repeat:
//! `GPIO_FUNCn_IN_SEL_CFG` is one-based (signal `n` sits at `0x15c + 4 * (n - 1)`,
//! and [`InputSignal`](esp32p4_hal::gpio::InputSignal) values are the `n`), and
//! the LP block's `OUT_W1TC` is at `LP_GPIO + 0x10`, not next to `OUT_W1TS` at
//! `+0x0c` — `+0x08` is the plain output register.
//!
//! The pair matters: this board's GPIO2–GPIO3 short does not behave like a wire
//! (GPIO3 reads high whatever GPIO2 drives, and GPIO2 cannot be pulled low by
//! its own driver), so the example uses GPIO4–GPIO5. GPIO7–GPIO8 is equally
//! good; GPIO14–GPIO15 works too but those are the LP UART's default pads.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::gpio::{InputSignal, Pins};
use esp32p4_hal::lp_gpio;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};
use esp32p4_hal::uart::{Uart0, UartConfig};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_WAKE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_uart_wake.elf"));

/// Pad the LP core drives, and the pad it is wired to.
const DRIVE_PIN: u8 = 4;
const WATCH_PIN: u32 = 5;
/// Edges the UART has to count before it asks for a wake.
const WAKE_EDGES: u32 = 100;
/// Escape hatch, in milliseconds of light sleep.
const SLEEP_MS: u64 = 3_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    open_lp_sram(&dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    // `ClockTree` owns the clock block from here on; the GPIO and UART drivers
    // only borrow it, so hand them a second handle.
    let clkrst = unsafe { esp32p4_hal::pac::HP_SYS_CLKRST::steal() };

    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };

    // GPIO5: an ordinary HP input, its level taken from the wire.
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &clkrst);
    let mut watch = pins.pin::<5>();
    watch.into_input();

    // Point `UART0_RXD` at the pad. The watch pad is an ordinary HP pad, so the
    // matrix write and the pad's own GPIO function belong together.
    watch.set_input_signal(InputSignal::UART0_RXD_PAD_IN);

    let uart = Uart0::init(dp.UART0, &UartConfig::default().baudrate(115_200), &clkrst);
    uart.set_wakeup_edges(WAKE_EDGES);
    uart.regs().int_clr.write_bits(u32::MAX);

    // GPIO4: an LP output the image can drive, starting low.
    lp_gpio::arm_wakeup_output(DRIVE_PIN);

    let mut lp = LpCore::init(
        dp.LP_PERI,
        dp.LP_SYS,
        dp.PMU,
        clocks.lp(),
        Config {
            clock: LpClockSource::RcFast,
            ..Config::default()
        },
    );
    if let Err(error) = lp.load_elf(LP_WAKE) {
        let _ = writeln!(serial, "lp: load failed: {error:?}");
        park();
    }
    if let Err(error) = lp.start() {
        let _ = writeln!(serial, "lp: start failed: {error:?}");
        park();
    }
    let (_, _, pmu_regs) = lp.release();
    let pmu = Pmu::init(pmu_regs, dp.LP_TIMER, &clocks);

    // Let the image run and check the two links the wake depends on before
    // sleeping: the wire carries the edges, and the UART counts them.
    shared.set_arg0(1);
    shared.set_arg1(1 << DRIVE_PIN);
    let start = pmu.timer_ticks();
    let window = (pmu.timer_hz() / 10) as u64;
    let mut transitions = 0u32;
    let mut last = watch_level();
    while pmu.timer_ticks().wrapping_sub(start) < window {
        let now = watch_level();
        if now != last {
            transitions += 1;
            last = now;
        }
    }
    let _ = writeln!(
        serial,
        "wired pad saw {transitions} edges in {} ticks; UART wake-up raw {}",
        pmu.timer_ticks().wrapping_sub(start),
        wakeup_raw(&uart)
    );
    uart.regs().int_clr.write_bits(u32::MAX);

    pmu.wakeup_timer(SLEEP_MS * 1_000);
    let sources = Wakeup::HP_UART0 | Wakeup::TIMER0;
    let _ = writeln!(serial, "light sleeping with {:#x} armed", sources.bits());
    delay::delay_ms(200);
    let before = pmu.timer_ticks();
    let cause = pmu.light_sleep(sources, LightSleep::new());
    let slept = pmu.timer_ticks().wrapping_sub(before);
    let raw = wakeup_raw(&uart);

    let _ = writeln!(
        serial,
        "wake cause {:#x}, slept {slept} ticks, UART wake-up raw {raw}, LP drove {} edges",
        cause.bits(),
        shared.slot(2)
    );
    if cause.contains(Wakeup::HP_UART0) {
        let _ = writeln!(serial, "the UART's edge counter woke the core");
    } else {
        let _ = writeln!(
            serial,
            "the timer ended it: the UART never counted enough edges"
        );
    }
    park();
}

/// `UART0_RXD` level as the HP GPIO peripheral sees it, i.e. the wire.
fn watch_level() -> bool {
    // SAFETY: a fixed register block; the HP input register mirrors the pads.
    unsafe { &*esp32p4_hal::pac::GPIO::PTR }.r#in.read_bits() & (1 << WATCH_PIN) != 0
}

/// The UART's wake-up interrupt is the counter's status bit.
fn wakeup_raw(uart: &Uart0) -> u32 {
    (uart.regs().int_raw.read_bits() & esp32p4_hal::pac::uart0::IntRaw::WAKEUP_INT_RAW_MASK) >> 19
}

fn park() -> ! {
    loop {
        delay::delay_ms(1_000);
    }
}

/// Opens the LP SRAM clock gate and releases its reset, so the record the LP
/// image leaves behind can be read back.
fn open_lp_sram(clkrst: &esp32p4_hal::pac::LP_AON_CLKRST) {
    clkrst
        .lp_aonclkrst_lp_clk_en
        .set_lp_aonclkrst_ck_en_lp_ram();
    clkrst
        .lp_aonclkrst_lpmem_force
        .set_lp_aonclkrst_lpmem_clk_force_on();
    clkrst
        .lp_aonclkrst_lp_rst_en
        .clr_lp_aonclkrst_rst_en_lp_ram();
}
