//! Exercises the eFuse burn path **without burning anything**.
//!
//! The point of this example is the pair of switches that stand between the burn
//! code and the part:
//!
//! 1. it only exists when `esp32p4-hal` is built with the `efuse-burn` feature,
//!    which is why the binary is declared with `required-features`;
//! 2. `Efuse::burn` writes `PGM_CMD` only after `arm_hardware_burn`, and that
//!    starts `false` on every boot. This example never arms it, and asserts that
//!    the fuses are byte-for-byte unchanged afterwards.
//!
//! What does run is everything up to the command: the staging registers, the
//! Reed-Solomon checksum BLOCK1..BLOCK10 carry (computed by the ROM, as ESP-IDF
//! does), the mirror update and the read-back. It is the same shape as ESP-IDF's
//! `CONFIG_EFUSE_VIRTUAL`, so the sequence can be checked on a board whose fuses
//! are still worth something.
//!
//! ```text
//! cargo run --release --bin efuse_burn --features "efuse-burn"
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::efuse::{Burn, BurnError, Efuse, KeyPurpose};
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let mut efuse = Efuse::init(dp.EFUSE);

    defmt::warn!("simulation only: nothing below writes PGM_CMD");
    defmt::info!("burning armed? {}", efuse.hardware_burn_armed());

    // Everything the fuses say now, so the "unchanged" check at the end has
    // something to compare against.
    let mut before = [[0u32; 8]; 11];
    for (block, entry) in before.iter_mut().enumerate() {
        *entry = efuse.block_hardware(block).unwrap();
    }

    // 1. Reserve key block 1 for HMAC upstream use. On a real burn this is the
    //    step that spends the block.
    match efuse.burn_key_purpose(1, KeyPurpose::HmacUp) {
        Ok(Burn::Simulated) => defmt::info!("key block 1 purpose -> HmacUp: staged, not burned"),
        Ok(Burn::Hardware) => defmt::error!("key block 1 purpose was actually burned"),
        Err(error) => defmt::error!("key block 1 purpose refused: {:?}", error),
    }

    // 2. Write 32 bytes into key block 1 (BLOCK5), the way a key would be
    //    programmed: 0xA5 pattern, which only sets bits a blank block does not
    //    have.
    let mut key = [0u32; 8];
    for (index, word) in key.iter_mut().enumerate() {
        *word = 0xa5a5_a5a5 ^ (index as u32);
    }
    match efuse.burn(5, key) {
        Ok(Burn::Simulated) => defmt::info!(
            "key block 1 (BLOCK5) -> {:08x} {:08x} … {:08x}: staged, not burned",
            key[0],
            key[1],
            key[7],
        ),
        Ok(Burn::Hardware) => defmt::error!("key block 1 was actually burned"),
        Err(error) => defmt::error!("key block 1 refused: {:?}", error),
    }

    // 3. Read back through the driver: the mirror answers.
    defmt::info!(
        "mirror now says: purpose {:?}, BLOCK5 starts {:08x}",
        efuse.key_purpose(1).unwrap(),
        efuse.block(5).unwrap()[0],
    );

    // 4. Fuses only go from 0 to 1, so a burn that clears a bit has to be
    //    refused before it reaches the hardware.
    match efuse.burn(5, [0u32; 8]) {
        Err(BurnError::NotOnlyZeros) => defmt::info!("clearing bits refused: {:?}", BurnError::NotOnlyZeros),
        other => defmt::error!("clearing bits was not refused: {:?}", other),
    }

    // 5. The load-bearing check: the read registers still hold what they held
    //    before, so nothing reached the fuses.
    let mut unchanged = true;
    for (block, entry) in before.iter().enumerate() {
        if efuse.block_hardware(block).unwrap() != *entry {
            unchanged = false;
            defmt::error!("BLOCK{} changed!", block);
        }
    }
    defmt::info!("hardware unchanged: {}", unchanged);

    // 6. Dropping the simulated values is a read of the fuses away.
    efuse.refill_from_hardware();
    defmt::info!(
        "after refill: purpose {:?}, BLOCK5 blank {}",
        efuse.key_purpose(1).unwrap(),
        efuse.block(5).unwrap().iter().all(|word| *word == 0),
    );

    loop {
        core::hint::spin_loop();
    }
}
