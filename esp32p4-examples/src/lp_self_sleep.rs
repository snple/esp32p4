//! The LP core sleeps on its own request and the HP core wakes it again.
//!
//! This is the loop that makes the LP core a replacement for a wake stub: the
//! HP core arms nothing and sleeps nowhere, the LP image asks the PMU to stop it
//! (`PMU_LP_CPU_PWR1.SLEEP_REQ`), and the HP core pokes it back with
//! `HP_LP_CPU_COMM.HP_TRIGGER_LP` — the same hand-shake pair that carries the
//! LP→HP request in `deep_sleep_lp_wake`, used in the other direction.
//!
//! What to look for: the heartbeat stops once the image publishes `Sleeping`
//! (a halted core cannot advance it), and the image starts again from its entry
//! point when the HP core triggers it — a wake is a restart, not a resume. The
//! image counts its own entries in LP SRAM, so both sides agree on what
//! happened.
//!
//! ```text
//! cargo build --release --bin lp_self_sleep
//! ```
//!
//! ```text
//! heartbeat 26, state Some(Running)
//! the LP core is asleep: heartbeat 40 -> 40, state Some(Sleeping), boots 1
//! after the trigger: heartbeat 17, state Some(Running), boots 2
//! the LP core restarted from its entry point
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
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{Pmu, Wakeup};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared, LpState};
use esp32p4_lp::{Config, LpClockSource, LpCore};

const LP_IMAGE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_self_sleep.elf"));

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);
    open_lp_sram(&dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    // SAFETY: the shared window is fixed in LP SRAM.
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };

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
    if let Err(error) = lp.load_elf(LP_IMAGE) {
        let _ = writeln!(serial, "lp: load failed: {error:?}");
        park();
    }
    if let Err(error) = lp.start() {
        let _ = writeln!(serial, "lp: start failed: {error:?}");
        park();
    }
    let (_, _, pmu_regs) = lp.release();
    let pmu = Pmu::init(pmu_regs, dp.LP_TIMER, &clocks);
    // `LpCore::start` enables the HP-trigger wake source so the core can always be
    // poked; clear it for now, or a sleeping core wakes again immediately.
    pmu.wakeup_lp_core(Wakeup::empty());

    // Run it long enough to see it beating, then wait for it to sleep.
    delay::delay_ms(150);
    let _ = writeln!(
        serial,
        "heartbeat {}, state {:?}",
        shared.heartbeat(),
        state(&shared)
    );

    let mut asleep = false;
    for _ in 0..400 {
        if state(&shared) == Some(LpState::Sleeping) {
            asleep = true;
            break;
        }
        delay::delay_ms(10);
    }
    if !asleep {
        let _ = writeln!(
            serial,
            "the image never published Sleeping: state_raw {}, heartbeat {}, slot3 {}, slot2 {}",
            shared.state(),
            shared.heartbeat(),
            shared.slot(3),
            shared.slot(2)
        );
        park();
    }

    // A halted core cannot advance the heartbeat; two beats' worth of time is
    // enough to tell a halted core from a slow one.
    let stuck = shared.heartbeat();
    let boots = shared.slot(4);
    delay::delay_ms(60);
    let _ = writeln!(
        serial,
        "the LP core is asleep: heartbeat {stuck} -> {}, state {:?}, boots {boots}",
        shared.heartbeat(),
        state(&shared)
    );

    pmu.wakeup_lp_core(Wakeup::HP_CORE);
    pmu.trigger_lp_core();
    // One trigger is enough and the source is a level: leaving it enabled lets
    // the next sleep request wake the core again by itself.
    pmu.wakeup_lp_core(Wakeup::empty());
    delay::delay_ms(100);
    let _ = writeln!(
        serial,
        "after the trigger: heartbeat {}, state {:?}, boots {}",
        shared.heartbeat(),
        state(&shared),
        shared.slot(4)
    );
    if shared.slot(4) > boots {
        let _ = writeln!(serial, "the LP core restarted from its entry point");
    } else {
        let _ = writeln!(serial, "the LP core did not come back");
    }
    park();
}

/// The state the image published, decoded.
fn state(shared: &LpShared) -> Option<LpState> {
    LpState::from_raw(shared.state())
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
