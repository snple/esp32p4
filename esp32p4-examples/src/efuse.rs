//! Prints what the eFuse blocks say: chip version, factory MAC, flash/PSRAM
//! parameters, and the security fuses - secure boot, flash encryption, key
//! purposes and the JTAG/download switches - over the USB Serial/JTAG port.
//!
//! ```text
//! cargo run --bin efuse
//! ```
//!
//! The security section can be compared with `espflash board-info`, which reads
//! the same fields through its own eFuse driver.

#![no_std]
#![no_main]

// The default `defmt-usb` transport installs the USB Serial/JTAG logger; `main`
// opens its port first so log statements are not dropped.
// `--no-default-features --features defmt-rtt` selects RTT instead.
#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);

    let version = efuse.chip_version();
    let block = efuse.block_version();
    defmt::info!(
        "wafer v{}.{} (rev {}), cpll {} MHz, block v{}.{}, pkg {}",
        version.major(),
        version.minor(),
        version.revision(),
        version.cpll_hz() / 1_000_000,
        block.major(),
        block.minor(),
        efuse.package_version(),
    );
    defmt::info!(
        "mac {=[u8]:02x}, flash {:?}, page-size code {}, ecc {}, tpuw {} ms",
        efuse.mac(),
        efuse.flash_type(),
        efuse.flash_page_size_code(),
        efuse.flash_ecc_enabled(),
        efuse.flash_power_up_delay_ms(),
    );
    defmt::info!(
        "psram cap code {}, vendor {}, temp code {}",
        efuse.psram_capacity_code(),
        efuse.psram_vendor(),
        efuse.temperature_code(),
    );

    defmt::info!(
        "secure boot {} (sha384 {}), revoked {}/{}/{}, flash enc {} (crypt count {})",
        efuse.secure_boot_enabled(),
        efuse.secure_boot_sha384(),
        efuse.secure_boot_key_revoked(0).unwrap(),
        efuse.secure_boot_key_revoked(1).unwrap(),
        efuse.secure_boot_key_revoked(2).unwrap(),
        efuse.flash_encryption_enabled(),
        efuse.flash_crypt_count(),
    );
    defmt::info!(
        "rd_dis {=u32:#04x}, wr_dis {=u32:#010x}, huk gen state {}",
        efuse.read_disabled(),
        efuse.write_disabled(),
        efuse.huk_gen_state(),
    );
    defmt::info!(
        "jtag: pad {} usb {} soft {}; direct boot disabled {}, security download {}, uart print {}",
        efuse.pad_jtag_disabled(),
        efuse.usb_jtag_disabled(),
        efuse.soft_jtag_disable_bits(),
        efuse.direct_boot_disabled(),
        efuse.security_download_enabled(),
        efuse.uart_print_control(),
    );

    // One line per key block: what it is for, whether it can still be read, and
    // whether anything was ever burned into it.
    for key in 0..6 {
        let block = efuse.block(key + 4).unwrap_or([0; 8]);
        let blank = block.iter().all(|word| *word == 0);
        defmt::info!(
            "key block {}: {:?}, readable {}, {}",
            key,
            efuse.key_purpose(key).unwrap(),
            efuse.block_readable(key + 4),
            if blank { "blank" } else { "burned" },
        );
    }

    // The eFuse version decides whether the CPLL runs at 360 or 400 MHz, so the
    // tree no longer needs a hand-written `Sources` table.
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    defmt::info!(
        "root {} MHz, cpu {} MHz, apb {} MHz",
        clocks.root_hz() / 1_000_000,
        clocks.cpu_hz() / 1_000_000,
        clocks.apb_hz() / 1_000_000,
    );

    loop {
        core::hint::spin_loop();
    }
}
