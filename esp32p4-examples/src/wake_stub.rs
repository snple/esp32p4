//! Deep sleep with a wake stub: code that runs before the boot.
//!
//! The chip's reset vector is pointed at LP SRAM, so the HP core starts there
//! instead of in the mask ROM when the sleep wakes it. The stub counts the
//! boots, records that it ran, and then hands over to the ROM — which is the
//! first half of "look at the world before deciding whether to boot at all"
//! (`esp32p4_hal::wake_stub` explains the mechanism and what is still missing).
//!
//! The image below is 68 bytes of RISC-V, assembled from:
//!
//! ```text
//!     .option norvc
//! _stub:
//!     li   sp, 0x5010F000          # stack in LP SRAM
//!     li   t0, 0x5010E000          # the record the boot reads
//!     lw   t1, 0(t0)               # boot counter
//!     addi t1, t1, 1
//!     sw   t1, 0(t0)
//!     li   t2, 0x53545542          # "BUTS": the stub ran
//!     sw   t2, 4(t0)
//!     li   t3, 0x50111014          # LP_AON_CLKRST.HPCPU_RESET_CTRL0
//!     lw   t4, 0(t3)
//!     li   t5, 0xFFFF7FFF          # clear hpcore0_stat_vector_sel
//!     and  t4, t4, t5
//!     sw   t4, 0(t3)
//!     li   t6, 0x4FC00000          # back to the ROM
//!     jr   t6
//! ```
//!
//! ```text
//! cargo run --bin wake_stub
//! -->
//! reset Some(PowerDown), wake cause 0x2000
//! the stub ran: 1 boot through it, seen from the application
//! ```
//!
//! An image is built for a fixed address, so it is not Rust source compiled with
//! this application: it is assembled separately and embedded as bytes.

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
use esp32p4_hal::pmu::{DeepSleep, Pmu, Wakeup};
use esp32p4_hal::system::{Cpu, reset_reason};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_hal::wake_stub;

/// How long the chip stays down.
const SLEEP_US: u64 = 2_000_000;

/// Where the stub's record lives, below the LP core's shared window.
const RECORD: usize = 0x5010_e000;
const STUB_RAN: u32 = 0x5354_5542;

/// The stub image: 17 instructions, assembled from the listing above.
const STUB: [u8; 68] = [
    0x37, 0xf1, 0x10, 0x50, 0xb7, 0xe2, 0x10, 0x50, 0x03, 0xa3, 0x02, 0x00, 0x13, 0x03, 0x13, 0x00,
    0x23, 0xa0, 0x62, 0x00, 0xb7, 0x53, 0x54, 0x53, 0x93, 0x83, 0x23, 0x54, 0x23, 0xa2, 0x72, 0x00,
    0x37, 0x1e, 0x11, 0x50, 0x13, 0x0e, 0x4e, 0x01, 0x83, 0x2e, 0x0e, 0x00, 0x37, 0x8f, 0xff, 0xff,
    0x13, 0x0f, 0xff, 0xff, 0xb3, 0xfe, 0xee, 0x01, 0x23, 0x20, 0xde, 0x01, 0xb7, 0x0f, 0xc0, 0x4f,
    0x67, 0x80, 0x0f, 0x00,
];

fn peek(address: usize) -> u32 {
    // SAFETY: fixed LP SRAM addresses, and the caller has opened its clock gate.
    unsafe { core::ptr::read_volatile(address as *const u32) }
}

fn poke(address: usize, value: u32) {
    // SAFETY: as above.
    unsafe { core::ptr::write_volatile(address as *mut u32, value) };
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    // The report is written right before the sleep, and anything still in the
    // console's FIFO when the domain goes down is lost: give the host time.
    delay::delay_ms(1_000);

    // LP SRAM keeps the stub's record across the sleep and the reset that ends
    // it, but its clock gate and reset line come out closed: reading it first
    // stalls the bus with nothing to show for it.
    open_lp_sram(&dp.LP_AON_CLKRST);

    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);
    disarm_rtc_watchdog();

    // `LP_STORE8[0]` is the bit `Pmu::deep_sleep` sets, and the only thing that
    // makes the wake status trustworthy: the register keeps whatever the last
    // light sleep returned.
    let lp_sys = unsafe { &*esp32p4_hal::pac::LP_SYS::PTR };
    let woke = lp_sys.lp_store8.read_bits() & 1 != 0;
    lp_sys.lp_store8.modify_bits(|v| v & !1);

    let ran = peek(RECORD + 4) == STUB_RAN;
    if !ran {
        // LP SRAM has no initialiser: a record that was never written is noise.
        poke(RECORD, 0);
    }
    let _ = writeln!(
        serial,
        "reset {:?}, wake cause {:#x} (woke {woke}), armed {}",
        reset_reason(Cpu::ProCpu),
        if woke { pmu.wake_cause().bits() } else { 0 },
        wake_stub::is_armed()
    );
    let _ = writeln!(
        serial,
        "the stub {}: {} boot(s) went through it",
        if ran { "ran" } else { "did not run" },
        peek(RECORD)
    );

    // The stub already cleared the vector so that its own jump into the ROM
    // boots normally; nothing else is needed here, and the next run installs it
    // again before sleeping.
    pmu.wakeup_timer(SLEEP_US);
    arm_rtc_watchdog(pmu.slow_hz() * 5);
    // Start the record from a known state, so the count that comes back is this
    // sleep's and not whatever the previous image left in LP SRAM.
    poke(RECORD, 0);
    poke(RECORD + 4, 0);
    // SAFETY: the LP SRAM clock gate is open above, the image is linked at
    // `wake_stub::IMAGE_BASE`, and nothing else uses that area in this example.
    unsafe { wake_stub::install(&STUB) };
    let _ = writeln!(
        serial,
        "deep sleeping; the stub at {:#x} runs first on the wake",
        wake_stub::IMAGE_BASE
    );
    delay::delay_ms(300);
    pmu.deep_sleep(Wakeup::TIMER0, DeepSleep::new().keep_watchdog_running());
}

/// Opens the LP SRAM clock gate and releases its reset.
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

/// Stops the RTC watchdog left armed by the run before this one.
fn disarm_rtc_watchdog() {
    use esp32p4_hal::pac::LP_WDT;

    // SAFETY: a fixed MMIO block; the sequence is the vendor HAL's
    // `wdt_hal_write_protect_disable` + `wdt_hal_disable` +
    // `wdt_hal_write_protect_enable`.
    unsafe {
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.config0.modify_bits(|v| v & !(1 << 31));
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
    }
}

/// Arms the RTC watchdog to reset the chip after `ticks` LP slow-clock ticks.
fn arm_rtc_watchdog(ticks: u32) {
    use esp32p4_hal::pac::{LP_AON_CLKRST, LP_WDT};

    // SAFETY: a fixed MMIO block, and the register writes are the sequence the
    // vendor HAL uses (`wdt_hal_init` + `wdt_hal_config_stage`).
    unsafe {
        (&*LP_AON_CLKRST::PTR)
            .lp_aonclkrst_lp_rst_en
            .modify_bits(|v| {
                v & !esp32p4_hal::pac::lp_aon_clkrst::LpAonclkrstLpRstEn::LP_AONCLKRST_RST_EN_LP_WDT
            });
        let wdt = &*LP_WDT::PTR;
        wdt.wprotect.write_bits(0x50d8_3aa1);
        wdt.date
            .modify_bits(|v| v | esp32p4_hal::pac::lp_wdt::Date::CLK_EN);
        wdt.config0
            .write_bits((1 << 31) | (4 << 28) | (1 << 13) | (1 << 11) | (1 << 10));
        wdt.config1.write_bits(ticks);
        wdt.wprotect.write_bits(0);
        wdt.int_clr.write_bits(u32::MAX);
        wdt.feed.write_bits(esp32p4_hal::pac::lp_wdt::Feed::FEED);
    }
}
