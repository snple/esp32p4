//! USB Audio Class 2.0 sound card: the high-speed OTG core ⇄ I2S0 ⇄ ES8311.
//!
//! The host sees one playback stream (speaker) and one capture stream
//! (microphone), mono 48 kHz / 16 bit, and can mute and change the volume of the
//! speaker through the UAC 2.0 Feature Unit.
//!
//! ```text
//! host ══ USB_OTG20 ══ Uac2Class ── software rings ── I2S0 TX ─┐
//!                                                            ES8311
//! host ══ USB_OTG20 ══ Uac2Class ── software rings ── I2S0 RX ─┘
//! ```
//!
//! Wiring (the ESP32-P4-Function-EV-Board codec header):
//!
//! | Signal | GPIO |
//! |--------|------|
//! | I2C SDA | 7 |
//! | I2C SCL | 8 |
//! | I2S MCLK | 13 |
//! | I2S SCLK | 12 |
//! | I2S ASDOUT (codec → SoC) | 11 |
//! | I2S LRCK | 10 |
//! | I2S DSDIN (SoC → codec) | 9 |
//!
//! Every buffer is in internal SRAM and handed to the DMA through the GDMA
//! engine; the USB side is polled in the main loop, so one pass has to stay
//! well under a millisecond: both isochronous endpoints carry one 96-byte
//! packet per millisecond.
//!
//! ```text
//! cargo run --bin usb_uac2
//! ```

#![no_std]
#![no_main]

#[path = "es8311.rs"]
mod es8311;

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use esp32p4_hal::apll::Apll;
use esp32p4_hal::cache;
use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::dma::{AhbDma, Descriptor};
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::gpio::signal::{InputSignal, OutputSignal};
use esp32p4_hal::gpio::{PinOps, Pins};
use esp32p4_hal::i2c::{I2c0, I2cConfig};
use esp32p4_hal::i2s::{ClockSource, I2s0, Slot, Standard, StandardConfig};
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;
use esp32p4_usb::class::uac2::{Format, StreamConfig, TerminalType, Uac2ClassBuilder};
use esp32p4_usb::{HsResources, UsbBusAllocator, UsbDeviceBuilder, UsbHs};

/// Sampling rate of both streams.
const RATE: u32 = 48_000;
/// Bytes one I2S frame occupies: two 16-bit slots, the mono sample twice.
const FRAME_BYTES: usize = 4;
/// BCK cycles per I2S frame (two 16-bit slots).
const BCK_PER_FRAME: u32 = 32;
/// Delay compensation: the frequency the APLL is tuned to.
const APLL_HZ: u32 = 24_576_000;

/// Bytes of the transmit ring kept filled ahead of the DMA read pointer.
///
/// Four milliseconds: enough to absorb the scheduling jitter between two USB
/// packets without adding audible latency.
const LOOKAHEAD: u64 = 768;
/// Bytes kept between the receive DMA's write pointer and the software read
/// pointer, so a frame is never read while the engine is still writing it.
const SYNC_MARGIN: u64 = 512;

/// The transmit engine walks two descriptors: an 8190-byte ring, 42 ms of
/// stereo frames.
const TX_RING_LEN: usize = 2 * esp32p4_hal::dma::descriptor::MAX_LEN;
/// The receive half sizes its frame with `RX_EOF_NUM`, which has to match the
/// descriptor, so a receive ring is a single 4095-byte descriptor (21 ms).
const RX_RING_LEN: usize = esp32p4_hal::dma::descriptor::MAX_LEN;

/// Largest packet either direction may carry (one millisecond of mono 16-bit).
const PACKET_MAX: usize = 128;
/// Frames moved between the software queue and the DMA ring per pass: one
/// millisecond at the stream rate.
const MAX_CHUNK_FRAMES: usize = RATE as usize / 1_000;

static mut TX_RING: [u8; TX_RING_LEN] = [0; TX_RING_LEN];
static mut RX_RING: [u8; RX_RING_LEN] = [0; RX_RING_LEN];
static mut TX_DESCRIPTORS: [Descriptor; 2] = [const { Descriptor::new() }; 2];
static mut RX_DESCRIPTORS: [Descriptor; 1] = [const { Descriptor::new() }; 1];

static RATES: [u32; 1] = [RATE];

/// Byte ring between the USB packets and the DMA pointer bookkeeping.
struct ByteQueue<const N: usize> {
    buf: [u8; N],
    head: usize,
    len: usize,
}

impl<const N: usize> ByteQueue<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            head: 0,
            len: 0,
        }
    }

    /// Append bytes; the oldest ones are dropped when the queue is full.
    fn push(&mut self, data: &[u8]) {
        for &byte in data {
            if self.len == N {
                self.head = (self.head + 1) % N;
                self.len -= 1;
            }
            self.buf[(self.head + self.len) % N] = byte;
            self.len += 1;
        }
    }

    /// Copy up to `out.len()` bytes into `out` without consuming them.
    fn peek_into(&self, out: &mut [u8]) -> usize {
        let n = core::cmp::min(out.len(), self.len);
        for (i, slot) in out[..n].iter_mut().enumerate() {
            *slot = self.buf[(self.head + i) % N];
        }
        n
    }

    /// Copy up to `out.len()` bytes into `out` and consume them.
    fn pop_into(&mut self, out: &mut [u8]) -> usize {
        let n = self.peek_into(out);
        self.discard(n);
        n
    }

    /// Drop the first `n` bytes.
    fn discard(&mut self, n: usize) {
        let n = core::cmp::min(n, self.len);
        self.head = (self.head + n) % N;
        self.len -= n;
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

/// Copy `data` into a ring that the DMA is walking, flushing the cache lines so
/// the engine sees the new bytes.
fn ring_write(ring: &mut [u8], pos: u64, data: &[u8]) {
    let len = ring.len();
    let start = (pos % len as u64) as usize;
    let first = core::cmp::min(data.len(), len - start);
    ring[start..start + first].copy_from_slice(&data[..first]);
    cache::writeback(ring.as_ptr().wrapping_add(start).cast(), first);
    if first < data.len() {
        let rest = data.len() - first;
        ring[..rest].copy_from_slice(&data[first..]);
        cache::writeback(ring.as_ptr().cast(), rest);
    }
}

/// Copy bytes the DMA has written out of a ring, dropping the cached copies
/// first so the core reads what the engine stored.
fn ring_read(ring: &[u8], pos: u64, out: &mut [u8]) {
    let len = ring.len();
    let start = (pos % len as u64) as usize;
    let first = core::cmp::min(out.len(), len - start);
    cache::invalidate(ring.as_ptr().wrapping_add(start).cast(), first);
    out[..first].copy_from_slice(&ring[start..start + first]);
    if first < out.len() {
        let rest = out.len() - first;
        cache::invalidate(ring.as_ptr().cast(), rest);
        out[first..].copy_from_slice(&ring[..rest]);
    }
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();

    // ── Clock tree ──────────────────────────────────────────────────────────
    // The bootloader leaves the CPU at a quarter of the CPLL (100 MHz). The
    // isochronous endpoints need the loop to come back well inside a
    // millisecond, and every cache flush around the DMA rings is four times
    // cheaper at the top step.
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let boot_hz = clocks.cpu_hz();
    let cpll_hz = clocks.sources().cpll_hz;
    if boot_hz < cpll_hz {
        // SAFETY: the CPLL is already at `cpll_hz` and gated on, the chain the
        // switch builds is the top step this die supports (MEM = CPU/2, APB =
        // CPU/4), and the flash has its own clock.
        unsafe { clocks.set_cpu_frequency(cpll_hz / 1_000_000) };
    }
    let cpu_hz = clocks.cpu_hz();
    let (clkrst, lp_clkrst) = clocks.release();
    // `delay::micros` counts `mtime`, whose rate is the CPU clock; without this
    // it keeps assuming the 100 MHz boot rate.
    let _machine_timer = MachineTimer::init(cpu_hz);

    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &clkrst, &lp_clkrst);
    defmt::info!("clock: cpu {=u32} Hz", cpu_hz);

    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &clkrst);

    // ── I2S pads ────────────────────────────────────────────────────────────
    let mut mclk = pins.pin::<13>();
    mclk.route_output_signal(OutputSignal::I2S0_MCLK_PAD_OUT);
    let mut bck = pins.pin::<12>();
    bck.route_output_signal(OutputSignal::I2S0_O_BCK_PAD_OUT);
    let mut ws = pins.pin::<10>();
    ws.route_output_signal(OutputSignal::I2S0_O_WS_PAD_OUT);
    let mut dsdout = pins.pin::<9>();
    dsdout.route_output_signal(OutputSignal::I2S0_O_SD_PAD_OUT);
    let mut asdin = pins.pin::<11>();
    asdin.route_input_signal(InputSignal::I2S0_I_SD_PAD_IN);
    let _pads = (mclk, bck, ws, dsdout, asdin);

    // ── I2C and codec ───────────────────────────────────────────────────────
    let i2c = I2c0::init(dp.I2C0, &I2cConfig::default().frequency(400_000), &clkrst);
    let mut scl = pins.pin::<8>();
    let mut sda = pins.pin::<7>();
    scl.set_pull_up_enabled(true);
    sda.set_pull_up_enabled(true);
    i2c.set_pins(scl, sda);

    let mut codec = es8311::Es8311::new(&i2c, es8311::DEFAULT_ADDRESS);

    // ── I2S clocks: the APLL gives an exact 12.288 MHz MCLK ─────────────────
    let i2s = I2s0::init(dp.I2S0, &clkrst, &lp_clkrst);
    let apll = Apll::enable(APLL_HZ, &lp_clkrst, &dp.PMU).ok();
    if let Some(apll) = &apll {
        i2s.set_clock_source(&clkrst, ClockSource::Apll, apll.frequency_hz());
    } else {
        defmt::warn!("APLL unavailable, MCLK comes from the crystal");
    }

    let tx_config = StandardConfig {
        sample_rate: RATE,
        data_bits: 16,
        slot_bits: 16,
        slot: Slot::Both,
        standard: Standard::Philips,
        ws_idle_high: false,
        mclk_multiple: 256,
        master: true,
    };
    let rx_config = StandardConfig {
        master: false,
        ..tx_config
    };
    let tx_clock = i2s.tx_configure(&clkrst, &tx_config);
    let rx_clock = i2s.rx_configure(&clkrst, &rx_config);
    // The receive half takes BCK and WS from the transmit half inside the
    // peripheral, so a full-duplex stream needs no external clock wiring.
    i2s.share_bck_ws(true);
    match &tx_clock {
        Ok(clock) => defmt::info!(
            "I2S: {=u32} Hz MCLK, {=u32} Hz BCK ({} source)",
            clock.mclk_hz,
            clock.bclk_hz,
            if apll.is_some() { "APLL" } else { "crystal" },
        ),
        Err(_) => defmt::warn!("I2S: transmit half could not be configured"),
    }
    if rx_clock.is_err() {
        defmt::warn!("I2S: receive half could not be configured");
    }

    // ── Codec bring-up (MCLK is running by now) ─────────────────────────────
    if codec.probe().is_ok() {
        match codec.init(RATE, 16, es8311::Mode::Both) {
            Ok(()) => {
                let _ = codec.set_mute(false);
                let _ = codec.set_volume_x256(0); // 0 dB
                defmt::info!("ES8311: up at {=u32} Hz, mono DAC + ADC", RATE);
            }
            Err(_) => defmt::warn!("ES8311: register bring-up failed"),
        }
    } else {
        defmt::warn!(
            "ES8311: no answer at address {=u8:#04x}",
            es8311::DEFAULT_ADDRESS
        );
    }

    // ── DMA rings ───────────────────────────────────────────────────────────
    let dma = AhbDma::init(dp.AHB_DMA, &clkrst);
    let tx_dma = dma.tx_channel::<0>();
    let rx_dma = dma.rx_channel::<0>();

    // SAFETY: the buffers are only reachable through these references; nothing
    // else touches the statics.
    let tx_ring: &'static mut [u8] = unsafe { &mut *core::ptr::addr_of_mut!(TX_RING) };
    let rx_ring: &'static mut [u8] = unsafe { &mut *core::ptr::addr_of_mut!(RX_RING) };
    let tx_descriptors: &'static [Descriptor] = unsafe { &*core::ptr::addr_of!(TX_DESCRIPTORS) };
    let rx_descriptors: &'static [Descriptor] = unsafe { &*core::ptr::addr_of!(RX_DESCRIPTORS) };

    i2s.reset_tx_bck_counter();
    if let Err(error) = i2s.rx_stream_begin(&rx_dma, rx_ring, rx_descriptors) {
        defmt::warn!("I2S: receive ring could not start: {:?}", error);
    }
    if let Err(error) = i2s.tx_stream_begin(&tx_dma, tx_ring, tx_descriptors) {
        defmt::warn!("I2S: transmit ring could not start: {:?}", error);
    }

    // ── USB device ──────────────────────────────────────────────────────────
    let allocator = UsbBusAllocator::new(UsbHs::new(HsResources {
        clkrst: &clkrst,
        lp_aon_clkrst: &lp_clkrst,
        hp_sys: &dp.HP_SYS,
        lp_sys: &dp.LP_SYS,
    }));

    let mut audio = Uac2ClassBuilder::new()
        .playback(
            StreamConfig::new_discrete(Format::S16le, 1, &RATES, TerminalType::OutSpeaker).unwrap(),
        )
        .capture(
            StreamConfig::new_discrete(Format::S16le, 1, &RATES, TerminalType::InMicrophone)
                .unwrap(),
        )
        .build(&allocator);

    let mut device = UsbDeviceBuilder::new(&allocator, 0x303a, 0x1002)
        .manufacturer("Espressif")
        .product("ESP32-P4 USB Audio")
        .serial_number("p4-uac2")
        .build();

    // One packet per (micro)frame: 6 samples at high speed, 48 at full speed.
    // One packet per millisecond at either speed, because that is how the
    // class paces its endpoints.
    let capture_packet = (RATE as usize / 1_000) * 2;

    // ── Streaming state ─────────────────────────────────────────────────────
    let mut play_queue: ByteQueue<2048> = ByteQueue::new();
    let mut cap_queue: ByteQueue<2048> = ByteQueue::new();
    let mut packet = [0u8; PACKET_MAX];
    let mut mono = [0u8; MAX_CHUNK_FRAMES * 2];
    let mut stereo = [0u8; MAX_CHUNK_FRAMES * 4];
    let mut rx_frames = [0u8; MAX_CHUNK_FRAMES * 4];

    // Last frame handed to the DAC, repeated while the host's packets are
    // late: a held sample is far less audible than a gap of silence.
    let mut held: [u8; 2] = [0; 2];
    let mut last_bck = 0u32;
    let mut bck_total = 0u64;
    let mut play_written = 0u64;
    let mut cap_read = 0u64;
    let mut was_playing = false;
    let mut was_capturing = false;

    defmt::info!("USB: audio card ready");

    loop {
        device.poll(&mut [&mut audio]);

        // Position of the DMA read pointer, in I2S frames sent so far.
        let now = i2s.tx_bck_count();
        bck_total += u64::from(now.wrapping_sub(last_bck));
        last_bck = now;
        let consumed = (bck_total / u64::from(BCK_PER_FRAME)) * FRAME_BYTES as u64;

        // Mute/volume changes from the host go to the codec over I2C here,
        // outside the control handler.
        if let Some(change) = audio.take_control_change() {
            if codec.set_mute(change.muted).is_err() {
                defmt::warn!("ES8311: mute write failed");
            }
            if codec.set_volume_x256(change.volume).is_err() {
                defmt::warn!("ES8311: volume write failed");
            }
        }

        // ── Playback: USB packets into the software queue ───────────────────
        let playing = audio.playback_active();
        if playing != was_playing {
            was_playing = playing;
            play_queue.clear();
            defmt::info!(
                "playback: stream {}",
                if playing { "active" } else { "idle" }
            );
        }
        if playing {
            while let Ok(n) = audio.read(&mut packet) {
                play_queue.push(&packet[..n]);
            }
        }

        // ── Playback: keep the DMA ring filled (hold a frame when it lags) ──
        //
        // The ring is topped up in chunks of up to one millisecond, not frame
        // by frame: each write costs a cache flush, and once per millisecond is
        // enough to stay ahead of the DMA.
        let target = consumed + LOOKAHEAD;
        if play_written + FRAME_BYTES as u64 <= target {
            let frames = (((target - play_written) / FRAME_BYTES as u64)
                .min(MAX_CHUNK_FRAMES as u64)) as usize;
            let got = play_queue.pop_into(&mut mono[..frames * 2]);
            let have = got / 2;
            for i in 0..frames {
                let (lo, hi) = if i < have {
                    (mono[2 * i], mono[2 * i + 1])
                } else {
                    (held[0], held[1])
                };
                held = [lo, hi];
                // The codec is mono; put the same sample in both slots so it
                // lands on the channel the DAC uses.
                stereo[4 * i] = lo;
                stereo[4 * i + 1] = hi;
                stereo[4 * i + 2] = lo;
                stereo[4 * i + 3] = hi;
            }
            let bytes = frames * FRAME_BYTES;
            ring_write(tx_ring, play_written, &stereo[..bytes]);
            play_written += bytes as u64;
        }

        // ── Capture: I2S frames into the software queue, then into USB ──────
        let capturing = audio.capture_active();
        if capturing != was_capturing {
            was_capturing = capturing;
            cap_queue.clear();
            cap_read = consumed.saturating_sub(SYNC_MARGIN);
            defmt::info!(
                "capture: stream {}",
                if capturing { "active" } else { "idle" }
            );
        }

        if capturing {
            let mut behind = consumed.saturating_sub(cap_read + SYNC_MARGIN);
            while behind >= FRAME_BYTES as u64 {
                let frames = ((behind / FRAME_BYTES as u64).min(32)) as usize;
                let bytes = frames * FRAME_BYTES;
                ring_read(rx_ring, cap_read, &mut rx_frames[..bytes]);
                cap_read += bytes as u64;
                behind -= bytes as u64;
                for i in 0..frames {
                    // One mono sample per frame: the left slot.
                    cap_queue.push(&rx_frames[4 * i..4 * i + 2]);
                }
            }

            let n = cap_queue.peek_into(&mut packet[..capture_packet]);
            if n > 0 && audio.write(&packet[..n]).is_ok() {
                cap_queue.discard(n);
            }
        } else {
            // Keep the cursors together while the stream is off, so switching
            // it on does not replay whatever the ring holds.
            cap_read = consumed.saturating_sub(SYNC_MARGIN);
            cap_queue.clear();
        }
    }
}
