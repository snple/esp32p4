//! LP UART.
//!
//! The LP UART has the HP UART's register file without the update layer: writes
//! to `CONF0_SYNC` and `CLKDIV_SYNC` take effect immediately. Its baud-rate
//! generator runs from `LP_PERI_CLK`, so the divider depends on whichever LP
//! fast source the HP side selected before starting the core.
//!
//! TXD and RXD reach pads through the LP GPIO matrix, so any of GPIO0..15 can
//! carry them. Pointing both at the same pad loops the port back through the
//! pad, which is what the `lp_peripherals` example uses to check it without
//! wiring anything.

use crate::lp::clock;
use crate::lp::gpio::{self, InputSignal, OutputSignal, Pull};
use esp32p4_pac::{
    LP_PERI, LP_UART,
    lp_peri::{ClkEn, ResetEn},
    lp_uart::{ClkdivSync, Conf0Sync, Fifo, Status},
};

/// The UART's FIFO count fields are five bits wide, so the driver treats
/// sixteen entries as "full enough" whatever the real depth is.
const FIFO_HEADROOM: u32 = 16;

fn uart() -> &'static esp32p4_pac::lp_uart::RegisterBlock {
    // SAFETY: a fixed MMIO block; the handle is a view, not an owner.
    unsafe { &*LP_UART::PTR }
}

/// One LP UART, 8N1.
pub struct LpUart {
    /// The last baud rate asked for, kept for `baudrate()`.
    baud: u32,
}

impl LpUart {
    /// Enables the peripheral and routes TXD to `tx_pin` and RXD from
    /// `rx_pin` through the matrix.
    ///
    /// Passing the same pin for both loops the port back through that pad.
    pub fn init(tx_pin: u8, rx_pin: u8) -> Self {
        let mut uart = Self::enable();
        gpio::route_output_pad(tx_pin);
        gpio::route_input_pad(rx_pin, Pull::Up);
        gpio::connect_output(tx_pin, OutputSignal::UartTxd);
        gpio::connect_input(InputSignal::UartRxd, rx_pin);
        uart.set_baudrate(115_200);
        uart
    }

    /// Enables the peripheral with the LP IO MUX direct route, no matrix
    /// involved.
    ///
    /// Only GPIO14 and GPIO15 have a UART on their function 0 — `LP_UART_TXD_PAD`
    /// and `LP_UART_RXD_PAD` (TRM table 10.15-1) — so those are the pads this
    /// takes; passing anything else panics. This is the path ESP-IDF uses by
    /// default, and comparing it against [`new`](Self::new) tells a matrix
    /// problem apart from a UART one.
    pub fn init_direct(tx_pin: u8, rx_pin: u8) -> Self {
        assert_eq!(
            (tx_pin, rx_pin),
            (14, 15),
            "LP UART only reaches pads 14/15 directly"
        );
        let mut uart = Self::enable();
        gpio::route_direct_output(tx_pin);
        gpio::route_direct_input(rx_pin, Pull::Up);
        // The direct function is what the peripheral reads once `SIG_IN_SEL` is
        // clear; leaving it set keeps the receiver on the matrix.
        gpio::connect_input_const(InputSignal::UartRxd, false);
        gpio::disconnect_input(InputSignal::UartRxd);
        uart.set_baudrate(115_200);
        uart
    }

    /// Clocks and resets the block and sets 8N1, leaving the pads alone.
    fn enable() -> Self {
        clock::enable();
        // SAFETY: fixed MMIO blocks.
        let peri = unsafe { &*LP_PERI::PTR };
        peri.clk_en.modify_bits(|v| v | ClkEn::CK_EN_LP_UART);
        peri.reset_en.modify_bits(|v| v | ResetEn::RST_EN_LP_UART);
        peri.reset_en.modify_bits(|v| v & !ResetEn::RST_EN_LP_UART);

        let uart = uart();
        // `CONF1.CLK_EN` (bit 21) reads as "the block runs" but setting it
        // stops the port dead on v3.2, with or without hardware flow control;
        // the reset value 0 is what the working configuration has. Only the
        // FIFO memory gate in `CONF0` is needed.
        uart.conf1.write_bits(0);
        uart.conf0_sync.write_bits(Conf0Sync::MEM_CLK_EN);
        uart.conf0_sync.modify_bits(|v| {
            v | (3 << Conf0Sync::BIT_NUM_OFFSET) | (1 << Conf0Sync::STOP_BIT_NUM_OFFSET)
        });
        uart.conf0_sync
            .modify_bits(|v| v | Conf0Sync::RXFIFO_RST | Conf0Sync::TXFIFO_RST);
        uart.conf0_sync
            .modify_bits(|v| v & !(Conf0Sync::RXFIFO_RST | Conf0Sync::TXFIFO_RST));
        // No glitch filter: the reset value can swallow the first bits of a
        // frame when the divider is still the reset one.
        uart.rx_filt.write_bits(0);
        uart.int_ena.write_bits(0);
        uart.int_clr.write_bits(u32::MAX);

        Self { baud: 0 }
    }

    /// Sets the baud rate against the current `LP_PERI_CLK`.
    ///
    /// Returns the rate the divider actually produces.
    pub fn set_baudrate(&mut self, baud: u32) -> u32 {
        let source = clock::peri_hz();
        let scaled = (u64::from(source) << 4) / u64::from(baud);
        let integer = (scaled >> 4) as u32;
        let fraction = (scaled & 0xf) as u32;
        uart().clkdiv_sync.write_bits(
            (fraction << ClkdivSync::CLKDIV_FRAG_OFFSET) | (integer & ClkdivSync::CLKDIV_MASK),
        );
        self.baud = baud;
        (source << 4) / scaled.max(1) as u32
    }

    /// The configured baud rate.
    pub fn baudrate(&self) -> u32 {
        self.baud
    }

    /// Connects the transmitter to the receiver inside the peripheral, which
    /// checks the clock and the divider without any pad being involved.
    pub fn set_loopback(&mut self, enabled: bool) {
        let uart = uart();
        if enabled {
            uart.conf0_sync.modify_bits(|v| v | Conf0Sync::LOOPBACK);
        } else {
            uart.conf0_sync.modify_bits(|v| v & !Conf0Sync::LOOPBACK);
        }
    }

    /// Empties the receive FIFO.
    ///
    /// Needed whenever the transmit line is also wired to the receive line: the
    /// port then receives every byte it sends, and a later read would return
    /// those instead of the expected reply.
    ///
    /// Reads the FIFO out rather than pulsing `RXFIFO_RST`: the reset bit is
    /// sampled by the peripheral's own clock, and two back-to-back
    /// read-modify-write cycles can set and clear it before it is ever seen,
    /// which leaves the old bytes in place.
    pub fn clear_rx(&mut self) {
        // Let the last frame finish arriving before draining.
        for _ in 0..4_000 {
            core::hint::spin_loop();
        }
        while self.read_byte().is_some() {}
    }

    /// Reads everything the receive FIFO holds without waiting.
    ///
    /// Returns the number of bytes stored in `buf`; the return value can exceed
    /// `buf.len()` when more arrived.
    pub fn read_available(&mut self, buf: &mut [u8]) -> usize {
        let mut count = 0;
        while let Some(byte) = self.read_byte() {
            if count < buf.len() {
                buf[count] = byte;
            }
            count += 1;
        }
        count
    }

    /// The raw `LP_UART_INT_RAW` word: frame, parity and overflow flags.
    pub fn interrupt_flags(&self) -> u32 {
        uart().int_raw.read_bits()
    }

    /// The raw `LP_UART_STATUS` word, for diagnostics.
    pub fn status_raw(&self) -> u32 {
        uart().status.read_bits()
    }

    /// Bytes waiting in the receive FIFO.
    pub fn buffered(&self) -> u32 {
        (uart().status.read_bits() & Status::RXFIFO_CNT_MASK) >> Status::RXFIFO_CNT_OFFSET
    }

    /// Bytes waiting to leave through the transmit FIFO.
    pub fn pending(&self) -> u32 {
        (uart().status.read_bits() & Status::TXFIFO_CNT_MASK) >> Status::TXFIFO_CNT_OFFSET
    }

    /// Writes one byte, waiting for room.
    pub fn write_byte(&mut self, byte: u8) {
        while self.pending() >= FIFO_HEADROOM {
            core::hint::spin_loop();
        }
        uart().fifo.write_bits(u32::from(byte));
    }

    /// Writes a buffer.
    pub fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_byte(byte);
        }
    }

    /// Waits until the transmit FIFO is empty.
    ///
    /// Bounded: a transmitter that never reports idle must not hang the image,
    /// and the caller can tell by reading [`pending`](Self::pending) after.
    pub fn flush(&mut self) {
        let mut spins = 0u32;
        while self.pending() != 0 {
            spins += 1;
            if spins > 2_000_000 {
                return;
            }
            core::hint::spin_loop();
        }
    }

    /// Reads one byte without waiting.
    pub fn read_byte(&mut self) -> Option<u8> {
        if self.buffered() == 0 {
            return None;
        }
        Some((uart().fifo.read_bits() & Fifo::RXFIFO_RD_BYTE_MASK) as u8)
    }

    /// Reads up to `buf.len()` bytes, waiting for each one.
    pub fn read(&mut self, buf: &mut [u8]) -> usize {
        for (index, slot) in buf.iter_mut().enumerate() {
            // A bounded wait: an absent byte must not hang the image.
            let mut spins = 0u32;
            while self.buffered() == 0 {
                spins += 1;
                if spins > 2_000_000 {
                    return index;
                }
                core::hint::spin_loop();
            }
            *slot = (uart().fifo.read_bits() & Fifo::RXFIFO_RD_BYTE_MASK) as u8;
        }
        buf.len()
    }
}
