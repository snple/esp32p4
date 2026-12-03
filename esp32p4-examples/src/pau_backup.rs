//! Moving a peripheral's registers with the PAU's register DMA.
//!
//! [`Retention`] describes what a sleep has to save; this example runs the same
//! list by hand, which is how the descriptor layout and the block's hand-shake
//! are checked without putting a sleep in the way:
//!
//! 1. write a marker into `MCPWM0.TIMER0_CFG0` and into a second word of the
//!    same block;
//! 2. back the block up (`Retention::backup`, entry 3, register → memory);
//! 3. clobber both words, which is what the power-down would do;
//! 4. restore, and read them back.
//!
//! A second round does the same with an address-map node, which copies only the
//! words a bitmap selects — the form a peripheral with holes in its register map
//! needs. A third one hands the same list to the PMU instead: the state machine
//! runs the backup on the way into a light sleep and the restore on the way out,
//! which is what a sleep that powers a domain down will need.
//!
//! The witness registers do not implement all 32 bits, so the markers are taken
//! from the bits they do implement — otherwise a copy that worked would look
//! like one that did not.
//!
//! ```text
//! cargo build --release --bin pau_backup
//! ```
//!
//! Measured on the ESP32-P4 v3.2 board:
//!
//! ```text
//! writable bits: 0x03ffffff 0x0000001f
//! continuous: wrote 0x03abcdef/0x0000000d, after backup 0x00000000/0x00000000
//! continuous: restored 0x03abcdef/0x0000000d -> ok
//! addr map: wrote 0x03abcdef/0x0000000d, after backup 0x00000000/0x00000000
//! addr map: restored 0x03abcdef/0x0000000d -> ok
//! sleep: wake cause 0x2000
//! sleep, driven by the PMU: kept 0x03abcdef/0x0000000d, backup buffer 0x03abcdef/0x0000000d -> ok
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
use esp32p4_hal::pau::Retention;
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Descriptors and their buffers live here. For a sleep this has to be memory
/// the sleep keeps; for a software transfer any RAM will do.
static mut SCRATCH: [u32; 1280] = [0; 1280];

/// `MCPWM0` is a peripheral no other part of this program uses, and its
/// registers come back reset when `PD_TOP` goes down — which makes them a
/// witness both here and in the sleep that follows.
const MCPWM0_BASE: u32 = 0x500c_0000;
const TIMER0_CFG0: u32 = 0x04;
const TIMER0_CFG1: u32 = 0x08;

/// How long the sleeps last, in microseconds.
const SLEEP_US: u64 = 200_000;

const FIRST: u32 = 0x03ab_cdef;
const SECOND: u32 = 0x0bad_f00d;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    delay::delay_ms(1_500);

    open_witness_clock();

    // The witness registers do not implement all 32 bits (the timer's period is
    // 18 bits and its prescaler 8), so the markers have to be chosen inside the
    // bits that survive a plain write — otherwise a copy that worked would look
    // like one that did not. All-ones tells us which bits those are.
    write_witness(u32::MAX, u32::MAX);
    let (mask0, mask1) = read_witness();
    write_witness(0, 0);
    let _ = writeln!(serial, "writable bits: {mask0:#010x} {mask1:#010x}");

    let first = FIRST & mask0;
    let second = SECOND & mask1;

    // SAFETY: this program is the only user of the scratch area, and it hands
    // out one `Retention` over it at a time.
    let scratch = unsafe { &mut *core::ptr::addr_of_mut!(SCRATCH) };

    // One node, two consecutive words: `TIMER0_CFG0` and `TIMER0_CFG1`.
    {
        let mut retention = Retention::new(scratch);
        retention.continuous(MCPWM0_BASE + TIMER0_CFG0, 2);
        write_witness(first, second);
        let backed_up = retention.backup();
        // Whatever the sleep did to the domain, the registers are reset now.
        write_witness(0, 0);
        let after_backup = read_witness();
        let restored = retention.restore();
        let after_restore = read_witness();
        let _ = writeln!(
            serial,
            "continuous: wrote {first:#010x}/{second:#010x}, after backup {:#010x}/{:#010x}",
            after_backup.0, after_backup.1
        );
        let _ = writeln!(
            serial,
            "continuous: restored {:#010x}/{:#010x} -> {}",
            after_restore.0,
            after_restore.1,
            verdict(backed_up.is_ok() && restored.is_ok(), after_restore == (first, second))
        );
    }

    // The same two words through an address-map node: the bitmap selects both,
    // so the result has to match.
    {
        let mut retention = Retention::new(scratch);
        retention.addr_map(MCPWM0_BASE + TIMER0_CFG0, [0b11, 0, 0, 0], 2);
        write_witness(first, second);
        let backed_up = retention.backup();
        write_witness(0, 0);
        let after_backup = read_witness();
        let restored = retention.restore();
        let after_restore = read_witness();
        let _ = writeln!(
            serial,
            "addr map: wrote {first:#010x}/{second:#010x}, after backup {:#010x}/{:#010x}",
            after_backup.0, after_backup.1
        );
        let _ = writeln!(
            serial,
            "addr map: restored {:#010x}/{:#010x} -> {}",
            after_restore.0,
            after_restore.1,
            verdict(backed_up.is_ok() && restored.is_ok(), after_restore == (first, second))
        );
    }

    // Now the same list, driven by the sleep state machine instead of by hand.
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(
        unsafe { esp32p4_pac::HP_SYS_CLKRST::steal() },
        unsafe { esp32p4_pac::LP_AON_CLKRST::steal() },
        &efuse,
    );
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

    // The list is handed to the state machine instead of to a software trigger:
    // the backup runs as the sleep begins and the restore as it ends, both with
    // the CPU stopped. Nothing is powered down here — the point is the
    // hand-over, and the buffer proves the backup ran.
    {
        let mut retention = Retention::new(scratch);
        retention.continuous(MCPWM0_BASE + TIMER0_CFG0, 2);
        write_witness(first, second);
        pmu.wakeup_timer(SLEEP_US);
        let cause = pmu.light_sleep_retaining(Wakeup::TIMER0, LightSleep::new(), &mut retention);
        let kept = read_witness();
        let backed_up = retention.buffer(0);
        let _ = writeln!(serial, "sleep: wake cause {:#x}", cause.bits());
        let _ = writeln!(
            serial,
            "sleep, driven by the PMU: kept {:#010x}/{:#010x}, backup buffer {:#010x}/{:#010x} -> {}",
            kept.0,
            kept.1,
            backed_up[0],
            backed_up[1],
            verdict(
                cause.contains(Wakeup::TIMER0),
                kept == (first, second) && backed_up == [first, second]
            )
        );
    }

    loop {
        delay::delay_ms(1_000);
    }
}

/// Opens `MCPWM0`'s clock gate and its APB interface.
///
/// A store to a peripheral whose clock is gated takes a bus error on this chip,
/// so the witness registers cannot be touched before this runs — and the block
/// also has to be out of reset before a write lands.
fn open_witness_clock() {
    // SAFETY: `ClockTree` is not used in this program; these are the only writes
    // to the block's gates.
    let clkrst = unsafe { &*esp32p4_pac::HP_SYS_CLKRST::PTR };
    clkrst.soc_clk_ctrl2.set_reg_mcpwm0_apb_clk_en();
    // Writes need the block out of reset as well, not just its bus clock.
    clkrst.hp_rst_en1.set_reg_rst_en_pwm0();
    clkrst.hp_rst_en1.clr_reg_rst_en_pwm0();
    clkrst.peri_clk_ctrl20.write_reg_mcpwm0_clk_div_num(0);
    clkrst.peri_clk_ctrl20.set_reg_mcpwm0_clk_en();
}

fn write_witness(first: u32, second: u32) {
    // SAFETY: the peripheral's clock and bus clock are on, and nothing else in
    // this program drives it.
    unsafe {
        let base = MCPWM0_BASE as *mut u32;
        base.add(TIMER0_CFG0 as usize / 4).write_volatile(first);
        base.add(TIMER0_CFG1 as usize / 4).write_volatile(second);
    }
}

fn read_witness() -> (u32, u32) {
    // SAFETY: as above.
    unsafe {
        let base = MCPWM0_BASE as *const u32;
        (
            base.add(TIMER0_CFG0 as usize / 4).read_volatile(),
            base.add(TIMER0_CFG1 as usize / 4).read_volatile(),
        )
    }
}

fn verdict(transfers: bool, contents: bool) -> &'static str {
    match (transfers, contents) {
        (true, true) => "ok",
        (false, _) => "THE TRANSFER FAILED",
        (true, false) => "TRANSFERS RAN, WRONG CONTENTS",
    }
}
