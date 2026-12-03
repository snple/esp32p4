//! Handing the core bias to the PVT loop.
//!
//! [`Pvt::enable_auto_dbias`] does what ESP-IDF's `ESP_ENABLE_PVT` does on every
//! boot: it lets the PVT block steer the core's bias (`DBIAS`) instead of
//! leaving it at the fixed value the PMU driver writes. The bias moves the core
//! voltage, so this example does three things:
//!
//! 1. prints the state before and after, including the bias value the generator
//!    is applying (`HP_DBIAS_VOL`), watched for half a second — once the loop
//!    owns it, this is what the loop does;
//! 2. **checks that the core still computes correctly** under the new bias:
//!    arithmetic against closed forms, and a 16 KB memory pattern copied and
//!    compared;
//! 3. does it again with the domain on the chip's own regulator, which is what
//!    the loop actually steers — the converter this board boots on is beyond
//!    it, so [`Pmu::run_from_internal_regulator`] hands the domain over first;
//! 4. sleeps on the RTC timer and re-arms on the way back, because a wake
//!    restarts the application.
//!
//! ```text
//! cargo build --release --bin pvt_dbias
//! ```
//!
//! On this board the checked call refuses, because the HP domain runs from the
//! external DC-DC and the internal regulator the loop steers is off. The
//! unchecked call then shows what the loop does there — it reads the rail, finds
//! the bias already where the converter put it, and leaves it alone:
//!
//! ```text
//! chip v3.2, block 102, eFuse rail gap 0b00011
//! before: source Software, bias 27, timer off
//! checked call refused: InternalRegulatorOff
//! unchecked: source Pvt, bias 27, timer on
//! bias over 500 ms: 27 27 27 27 27
//! stopped: source Software, bias 27, timer off
//! core check ok (arithmetic 4096 values, memory 16 KB)
//! handing the domain to the internal regulator (CPU 100 -> 40 MHz)
//! loop engaged on the regulator: source Pvt, bias 24, timer on
//! bias over five samples: 24 24 24 24 24
//! core check ok on the regulator (arithmetic 4096 values, memory 16 KB)
//! loop stopped: source Software, bias 24
//! back on the converter at 100 MHz
//! ```
//!
//! `HP_DBIAS_VOL` is the bias in use, whoever supplies the domain: `27` is the
//! converter's own setting, `24` the regulator's active one. Which of the two
//! the `before:` line shows depends on what the previous round left behind.
//!
//! The clock comes down to the crystal before the hand-over: the internal
//! regulator is the one the chip uses for power-up and sleep, not one that is
//! specified to feed the core at 100 MHz.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::clock::{ClockTree, RootSource};
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::pmu::{DeepSleep, Pmu, Wakeup};
use esp32p4_hal::pvt::Pvt;
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Sleep between rounds, in milliseconds.
const SLEEP_MS: u64 = 1_000;
/// The memory the check walks, in bytes.
const CHECK_BYTES: usize = 16 * 1024;

/// Two buffers the check uses; both live in `.bss` and are rebuilt every round.
static mut SOURCE: [u8; CHECK_BYTES] = [0; CHECK_BYTES];
static mut COPY: [u8; CHECK_BYTES] = [0; CHECK_BYTES];

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);
    let efuse = Efuse::init(dp.EFUSE);
    let version = efuse.chip_version();
    let block = efuse.block_version();
    let _ = writeln!(
        serial,
        "chip v{}.{}, block {}, eFuse rail gap {:#07b}",
        version.major(),
        version.minor(),
        block.revision(),
        efuse.lp_dcdc_dbias_vol_gap()
    );

    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let clkrst = unsafe { esp32p4_hal::pac::HP_SYS_CLKRST::steal() };
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);
    let pvt = Pvt::init(dp.PVT, &clkrst);

    let before = pvt.dbias(&pmu);
    let _ = writeln!(
        serial,
        "before: source {:?}, bias {}, timer {}",
        before.source,
        before.dbias,
        if before.timer_running { "on" } else { "off" }
    );

    // The checked call is the one an application should use: it refuses when
    // the loop has nothing to steer.
    match pvt.enable_auto_dbias(&pmu, &efuse) {
        Ok(()) => {
            let after = pvt.dbias(&pmu);
            let _ = writeln!(
                serial,
                "loop engaged: source {:?}, bias {}, timer {}",
                after.source,
                after.dbias,
                if after.timer_running { "on" } else { "off" }
            );
        }
        Err(error) => {
            let _ = writeln!(serial, "checked call refused: {error:?}");
        }
    }

    // The unchecked call runs the sequence anyway. On a board supplied by the
    // external converter that shows what the loop does without a rail to steer:
    // its bias reading walks to the top of the range. Nothing is at risk — the
    // regulator it steers is off — and the loop is stopped again below.
    pvt.enable_auto_dbias_unchecked(&pmu, &efuse);
    let engaged = pvt.dbias(&pmu);
    let _ = writeln!(
        serial,
        "unchecked: source {:?}, bias {}, timer {}",
        engaged.source,
        engaged.dbias,
        if engaged.timer_running { "on" } else { "off" }
    );
    let _ = write!(serial, "bias over 500 ms:");
    for _ in 0..5 {
        delay::delay_ms(100);
        let _ = write!(serial, " {}", pvt.dbias(&pmu).dbias);
    }
    let _ = writeln!(serial);

    pvt.disable_auto_dbias(&pmu);
    let stopped = pvt.dbias(&pmu);
    let _ = writeln!(
        serial,
        "stopped: source {:?}, bias {}, timer {}",
        stopped.source,
        stopped.dbias,
        if stopped.timer_running { "on" } else { "off" }
    );

    if core_check() {
        let _ = writeln!(
            serial,
            "core check ok (arithmetic 4096 values, memory {} KB)",
            CHECK_BYTES / 1024
        );
    } else {
        let _ = writeln!(
            serial,
            "CORE CHECK FAILED -- the bias is not safe on this board"
        );
    }
    delay::delay_ms(200);

    // --- on the chip's own regulator ---
    //
    // The loop steers the internal HP regulator, which this board switches off
    // in favour of its converter at boot. Give it something to regulate: the
    // CPU goes down to the crystal (the regulator is not meant to feed the core
    // at full speed), the domain moves onto the regulator, and the converter is
    // stopped.
    let boot_mhz = clocks.cpu_hz() / 1_000_000;
    let _ = writeln!(
        serial,
        "handing the domain to the internal regulator (CPU {boot_mhz} -> 40 MHz)"
    );
    // SAFETY: only the root mux changes, to the crystal every other clock in
    // the tree can divide from, and the tree runs slower afterwards.
    unsafe { clocks.set_root_source(RootSource::Xtal) };
    pmu.run_from_internal_regulator();
    match pvt.enable_auto_dbias(&pmu, &efuse) {
        Ok(()) => {
            let engaged = pvt.dbias(&pmu);
            let _ = writeln!(
                serial,
                "loop engaged on the regulator: source {:?}, bias {}, timer {}",
                engaged.source,
                engaged.dbias,
                if engaged.timer_running { "on" } else { "off" }
            );
            // The millisecond delays stretch while the CPU runs from the
            // crystal: `mtime` still counts the boot rate.
            let _ = write!(serial, "bias over five samples:");
            for _ in 0..5 {
                delay::delay_ms(100);
                let _ = write!(serial, " {}", pvt.dbias(&pmu).dbias);
            }
            let _ = writeln!(serial);
            if core_check() {
                let _ = writeln!(
                    serial,
                    "core check ok on the regulator (arithmetic 4096 values, memory {} KB)",
                    CHECK_BYTES / 1024
                );
            } else {
                let _ = writeln!(serial, "CORE CHECK FAILED on the regulator");
            }
            pvt.disable_auto_dbias(&pmu);
            let stopped = pvt.dbias(&pmu);
            let _ = writeln!(
                serial,
                "loop stopped: source {:?}, bias {}",
                stopped.source, stopped.dbias
            );
        }
        Err(error) => {
            let _ = writeln!(serial, "refused even on the regulator: {error:?}");
        }
    }
    pmu.switch_to_dcdc();
    // SAFETY: the CPLL is still running and the MSPI timing below 40 MHz is met
    // by the crystal, so the tree can go back to the rate it booted at.
    unsafe { clocks.set_cpu_frequency(boot_mhz) };
    let _ = writeln!(serial, "back on the converter at {boot_mhz} MHz");

    let _ = writeln!(
        serial,
        "sleeping {SLEEP_MS} ms (reset {:?}); the wake restarts the application",
        reset_reason(Cpu::ProCpu)
    );
    delay::delay_ms(200);
    pmu.wakeup_timer(SLEEP_MS * 1_000);
    pmu.deep_sleep(Wakeup::TIMER0, DeepSleep::new());
}

/// Arithmetic against closed forms, then a memory pattern copied and compared.
fn core_check() -> bool {
    // Integer multiply/divide, which exercises the multiplier and divider.
    let mut sum = 0u32;
    let mut squares = 0u64;
    for n in 1..=4096u32 {
        sum = sum.wrapping_add(n);
        squares = squares.wrapping_add(u64::from(n) * u64::from(n));
    }
    let closed_sum = 4096 * 4097 / 2;
    let closed_squares = 4096u64 * 4097 * 8193 / 6;
    if sum != closed_sum || squares != closed_squares {
        return false;
    }

    // Memory: fill a PRNG pattern, copy it byte by byte, compare.
    // SAFETY: both buffers are this program's own `.bss`, and nothing else runs
    // on this core while `main` holds them.
    unsafe {
        let source = &mut *core::ptr::addr_of_mut!(SOURCE);
        let copy = &mut *core::ptr::addr_of_mut!(COPY);
        let mut state = 0x1234_5678u32;
        for byte in source.iter_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *byte = (state >> 24) as u8;
        }
        for (dst, src) in copy.iter_mut().zip(source.iter()) {
            *dst = *src;
        }
        copy == source
    }
}
