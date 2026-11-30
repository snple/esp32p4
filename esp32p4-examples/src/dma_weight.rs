//! Shows that GDMA-AXI weighted arbitration shapes how two channels share the bus.
//!
//! Two channel pairs each copy 8 x 4095 bytes at the same time. With equal
//! weights they finish together; with 15:1 the high-weight pair finishes first
//! and the low-weight pair takes about twice as long. The weights are only
//! implemented from silicon v3.0 on — enabling them on an older die is refused
//! (and used to leave every transfer stuck, which is what the roadmap recorded).
//!
//! The weights are per direction: [`AxiRxChannel::set_weight`] is the receive
//! side, [`AxiTxChannel::set_weight`] the transmit side. Both halves of each
//! pair are given the same value here.

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::cache;
use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::dma::{
    AxiDma, BurstSize, Chain, DEFAULT_WEIGHT_TIMEOUT, Descriptor, Dummy, Owner, ReceiveChannel,
    TransmitChannel,
};
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Bytes per descriptor: the largest the 12-bit length field holds.
const PER_DESC: usize = 4095;
/// Descriptors per direction, per channel.
const DESCS: usize = 8;
/// Payload of one copy.
const BULK: usize = PER_DESC * DESCS;
/// Rounds each weight setting is measured over; the fastest round wins.
const TRIALS: usize = 5;

#[repr(align(128))]
struct Aligned<const N: usize>([u8; N]);

static mut SRC0: Aligned<BULK> = Aligned([0; BULK]);
static mut DST0: Aligned<BULK> = Aligned([0; BULK]);
static mut SRC1: Aligned<BULK> = Aligned([0; BULK]);
static mut DST1: Aligned<BULK> = Aligned([0; BULK]);
static mut DESCRIPTORS0: [Descriptor; 2 * DESCS] = [const { Descriptor::new() }; 2 * DESCS];
static mut DESCRIPTORS1: [Descriptor; 2 * DESCS] = [const { Descriptor::new() }; 2 * DESCS];

fn fill(buffer: &mut [u8], seed: u32) {
    for (index, byte) in buffer.iter_mut().enumerate() {
        *byte = (index as u32 * 13 + seed) as u8;
    }
}

/// Programs both pairs and starts their copies back to back.
///
/// Returns how long each pair took after the first `start_chain`, in
/// microseconds. `first` swaps which pair starts first, so the few cycles
/// between the two starts do not accumulate on one side.
fn round(dma: &AxiDma, first: bool) -> (u64, u64) {
    let tx0 = dma.tx_channel::<0>();
    let rx0 = dma.rx_channel::<0>();
    let tx1 = dma.tx_channel::<1>();
    let rx1 = dma.rx_channel::<1>();

    let src0 = unsafe { &mut *core::ptr::addr_of_mut!(SRC0) };
    let dst0 = unsafe { &mut *core::ptr::addr_of_mut!(DST0) };
    let src1 = unsafe { &mut *core::ptr::addr_of_mut!(SRC1) };
    let dst1 = unsafe { &mut *core::ptr::addr_of_mut!(DST1) };
    fill(&mut src0.0, 1);
    fill(&mut src1.0, 2);

    let descriptors0 = unsafe { &*core::ptr::addr_of!(DESCRIPTORS0) };
    let descriptors1 = unsafe { &*core::ptr::addr_of!(DESCRIPTORS1) };
    let (txd0, rxd0) = descriptors0.split_at(DESCS);
    let (txd1, rxd1) = descriptors1.split_at(DESCS);
    let chain_tx0 = Chain::new(txd0);
    let chain_rx0 = Chain::new(rxd0);
    let chain_tx1 = Chain::new(txd1);
    let chain_rx1 = Chain::new(rxd1);

    // Different dummy handshakes keep the two loops independent.
    tx0.reset();
    rx0.reset();
    tx0.connect_memory(Dummy::D6);
    rx0.connect_memory(Dummy::D6);
    tx0.check_owner(true);
    rx0.check_owner(true);
    tx0.data_burst_size(BurstSize::B64);
    rx0.data_burst_size(BurstSize::B64);
    tx0.auto_writeback(true);
    tx0.eof_till_data_popped(true);
    tx0.clear_all_interrupts();
    rx0.clear_all_interrupts();

    tx1.reset();
    rx1.reset();
    tx1.connect_memory(Dummy::D7);
    rx1.connect_memory(Dummy::D7);
    tx1.check_owner(true);
    rx1.check_owner(true);
    tx1.data_burst_size(BurstSize::B64);
    rx1.data_burst_size(BurstSize::B64);
    tx1.auto_writeback(true);
    tx1.eof_till_data_popped(true);
    tx1.clear_all_interrupts();
    rx1.clear_all_interrupts();

    chain_tx0.mount_eof(src0.0.as_mut_ptr(), BULK).unwrap();
    chain_rx0.mount(dst0.0.as_mut_ptr(), BULK).unwrap();
    chain_tx1.mount_eof(src1.0.as_mut_ptr(), BULK).unwrap();
    chain_rx1.mount(dst1.0.as_mut_ptr(), BULK).unwrap();

    // A hand-built chain does its own cache maintenance.
    cache::writeback(src0.0.as_ptr().cast(), BULK);
    cache::writeback_invalidate(dst0.0.as_mut_ptr().cast(), BULK);
    cache::writeback(src1.0.as_ptr().cast(), BULK);
    cache::writeback_invalidate(dst1.0.as_mut_ptr().cast(), BULK);

    let last0 = chain_rx0.get(DESCS - 1).unwrap();
    let last1 = chain_rx1.get(DESCS - 1).unwrap();

    let start = delay::micros();
    if first {
        rx0.start_chain(chain_rx0.head());
        tx0.start_chain(chain_tx0.head());
        rx1.start_chain(chain_rx1.head());
        tx1.start_chain(chain_tx1.head());
    } else {
        rx1.start_chain(chain_rx1.head());
        tx1.start_chain(chain_tx1.head());
        rx0.start_chain(chain_rx0.head());
        tx0.start_chain(chain_tx0.head());
    }

    let mut done0 = None;
    let mut done1 = None;
    while done0.is_none() || done1.is_none() {
        if done0.is_none() && last0.owner() == Owner::Cpu {
            done0 = Some(delay::micros() - start);
        }
        if done1.is_none() && last1.owner() == Owner::Cpu {
            done1 = Some(delay::micros() - start);
        }
        core::hint::spin_loop();
    }
    assert!(
        src0.0 == dst0.0 && src1.0 == dst1.0,
        "a concurrent copy returned wrong data"
    );
    (done0.unwrap(), done1.unwrap())
}

/// Measures the fastest of [`TRIALS`] rounds with `(weight0, weight1)`.
fn measure(dma: &AxiDma, weights: (u8, u8)) -> (u64, u64) {
    dma.rx_channel::<0>().set_weight(weights.0);
    dma.tx_channel::<0>().set_weight(weights.0);
    dma.rx_channel::<1>().set_weight(weights.1);
    dma.tx_channel::<1>().set_weight(weights.1);

    let mut best = (u64::MAX, u64::MAX);
    for trial in 0..TRIALS {
        let times = round(dma, trial % 2 == 0);
        if times.0 + times.1 < best.0 + best.1 {
            best = times;
        }
    }
    best
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let (clocks, _lp_aon) = clocks.release();
    let dma = AxiDma::init(dp.AXI_DMA, &clocks);

    if let Err(error) = dma.enable_weighted_arbitration(DEFAULT_WEIGHT_TIMEOUT) {
        defmt::info!("weighted arbitration unavailable: {:?}", error);
        loop {
            delay::delay_ms(1_000);
        }
    }
    assert!(
        dma.weighted_arbitration_enabled(),
        "WEIGHT_EN did not stick"
    );

    let fair = measure(&dma, (7, 7));
    let high_first = measure(&dma, (15, 1));
    let high_second = measure(&dma, (1, 15));
    defmt::info!("weights 7:7  -> pair0 {} us, pair1 {} us", fair.0, fair.1);
    defmt::info!(
        "weights 15:1 -> pair0 {} us, pair1 {} us",
        high_first.0,
        high_first.1
    );
    defmt::info!(
        "weights 1:15 -> pair0 {} us, pair1 {} us",
        high_second.0,
        high_second.1
    );

    // Equal weights finish together; 15:1 makes the low-weight pair take at
    // least a quarter longer. The margins are wide on purpose: the point is
    // that the weights act at all, not that they map to an exact ratio.
    assert!(
        fair.0 * 4 < fair.1 * 5 && fair.1 * 4 < fair.0 * 5,
        "equal weights should finish together"
    );
    assert!(
        high_first.0 * 4 < high_first.1 * 5,
        "weight 15 should beat weight 1"
    );
    assert!(
        high_second.1 * 4 < high_second.0 * 5,
        "weight 15 should beat weight 1 when swapped"
    );
    defmt::info!("dma weights: weighted arbitration works");

    loop {
        delay::delay_ms(1_000);
    }
}
