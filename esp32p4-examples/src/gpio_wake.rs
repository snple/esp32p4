//! Light sleep ended by the HP GPIO block's per-pad level detector.
//!
//! This is the pad wake that needs the HP domain alive: TRM chapter 11 says the
//! `GPIO_PINn.WAKEUP_ENABLE` / `INT_TYPE` detector only reaches a light sleep,
//! because with the HP domain powered down there is nothing left to compare the
//! pad against. Levels only — `INT_TYPE` 4 (low) and 5 (high) are the two
//! conditions it accepts.
//!
//! The level comes from the board's GPIO4–GPIO5 short: the LP core drives GPIO4
//! from the LP matrix while the HP core sleeps, and GPIO5 is an ordinary HP GPIO
//! input. That pair rather than one pad because a pad the LP matrix owns no
//! longer reaches the HP GPIO input register.
//!
//! An RTC-timer wake is armed alongside, so a detector that never fires ends in
//! a report instead of a longer sleep than asked for.
//!
//! An ordinary light sleep leaves the console alone, so everything below prints
//! in place.
//!
//! ```text
//! cargo run --release --bin gpio_wake
//! -->
//! pad 5 reads low; sleeping on the high level, timer at 3000 ms
//! wake cause 0x4, hp pads woken 0x20, woke by the pad
//! pad 5 now reads high
//! ```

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
use esp32p4_hal::gpio::Pins;
use esp32p4_hal::lp_gpio;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_WAKE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_pin_wake.elf"));

/// Pad the LP core drives, and the pad it is wired to.
const DRIVE_PIN: u8 = 4;
const WATCH_PIN: u32 = 5;
/// How long the LP core waits before it moves the pad.
const WAKE_DELAY_MS: u32 = 500;
/// Escape hatch: how long the timer is given before it ends the sleep itself.
const SLEEP_MS: u64 = 3_000;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    open_lp_sram(&dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    clocks.calibrate_lp_slow(dp.TIMG0);
    // `ClockTree` owns the clock block from here on; the GPIO driver only
    // borrows it, so hand it a second handle.
    let clkrst = unsafe { esp32p4_hal::pac::HP_SYS_CLKRST::steal() };
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };

    // GPIO5: an ordinary HP input, its level taken from the wire.
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &clkrst);
    let mut watch = pins.pin::<5>();
    watch.into_input();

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

    pmu.wakeup_gpio(1 << WATCH_PIN, 1 << WATCH_PIN);
    pmu.wakeup_timer(SLEEP_MS * 1_000);
    let _ = writeln!(
        serial,
        "pad {WATCH_PIN} reads {}; sleeping on the high level, timer at {SLEEP_MS} ms",
        if watch_level() { "high" } else { "low" }
    );
    shared.set_arg0(pmu.timer_hz() / 1_000 * WAKE_DELAY_MS);
    shared.set_arg1(1 << DRIVE_PIN);
    delay::delay_ms(200);

    let before = pmu.timer_ticks();
    let cause = pmu.light_sleep(Wakeup::HP_GPIO | Wakeup::TIMER0, LightSleep::new());
    let slept = pmu.timer_ticks().wrapping_sub(before);
    let _ = writeln!(
        serial,
        "wake cause {:#x}, hp status {:#x} (pad {WATCH_PIN}: {}), slept {slept} ticks — {}",
        cause.bits(),
        unsafe { &*esp32p4_hal::pac::GPIO::PTR }.status.read_bits(),
        watch.interrupt_status(),
        if cause.contains(Wakeup::HP_GPIO) {
            "woke by the pad"
        } else {
            "FAIL: the timer ended it"
        }
    );
    let _ = writeln!(
        serial,
        "pad {WATCH_PIN} now reads {}; the LP core drove pad {DRIVE_PIN} after {} ticks",
        if watch_level() { "high" } else { "low" },
        shared.slot(2)
    );
    park();
}

/// `GPIO5`'s level as the HP GPIO peripheral sees it.
fn watch_level() -> bool {
    // SAFETY: a fixed register block; the HP input register mirrors the pads.
    unsafe { &*esp32p4_hal::pac::GPIO::PTR }.r#in.read_bits() & (1 << WATCH_PIN) != 0
}

fn park() -> ! {
    loop {
        delay::delay_ms(1_000);
    }
}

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
