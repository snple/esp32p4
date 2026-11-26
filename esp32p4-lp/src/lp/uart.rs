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
use crate::regs::{
    LP_CK_EN_LP_UART, LP_RST_EN_LP_UART, LP_UART_CONF0_BIT_NUM_SHIFT, LP_UART_CONF0_MEM_CLK_EN,
    LP_UART_CONF0_RXFIFO_RST, LP_UART_CONF0_STOP_BIT_NUM_SHIFT, LP_UART_CONF0_TXFIFO_RST,
    LP_UART_CONF1_CLK_EN, LP_UART_STATUS_RX_CNT_SHIFT, LP_UART_STATUS_TX_CNT_SHIFT, lp_peri,
    lp_uart,
};

/// The UART's FIFO count fields are five bits wide, so the driver treats
/// sixteen entries as "full enough" whatever the real depth is.
const FIFO_HEADROOM: u32 = 16;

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
    pub fn new(tx_pin: u8, rx_pin: u8) -> Self {
        clock::enable();
        let peri = lp_peri();
        peri.clk_en.set(LP_CK_EN_LP_UART);
        peri.reset_en.set(LP_RST_EN_LP_UART);
        peri.reset_en.clear(LP_RST_EN_LP_UART);

        let uart = lp_uart();
        // Both gates: `LP_PERI` above gates the block, `CONF1.CLK_EN` and
        // `CONF0.MEM_CLK_EN` gate the register file and the FIFO memories.
        uart.conf1.write(LP_UART_CONF1_CLK_EN);
        uart.conf0.write(LP_UART_CONF0_MEM_CLK_EN);
        uart.conf0.modify(|v| {
            v | (3 << LP_UART_CONF0_BIT_NUM_SHIFT) | (1 << LP_UART_CONF0_STOP_BIT_NUM_SHIFT)
        });
        uart.conf0
            .modify(|v| v | LP_UART_CONF0_RXFIFO_RST | LP_UART_CONF0_TXFIFO_RST);
        uart.conf0
            .modify(|v| v & !(LP_UART_CONF0_RXFIFO_RST | LP_UART_CONF0_TXFIFO_RST));
        // No glitch filter: the reset value can swallow the first bits of a
        // frame when the divider is still the reset one.
        uart.rx_filt.write(0);
        uart.int_ena.write(0);
        uart.int_clr.write(u32::MAX);

        gpio::route_output_pad(tx_pin);
        gpio::route_input_pad(rx_pin, Pull::Up);
        gpio::connect_output(tx_pin, OutputSignal::UartTxd);
        gpio::connect_input(InputSignal::UartRxd, rx_pin);

        let mut uart = Self { baud: 0 };
        uart.set_baudrate(115_200);
        uart
    }

    /// Sets the baud rate against the current `LP_PERI_CLK`.
    ///
    /// Returns the rate the divider actually produces.
    pub fn set_baudrate(&mut self, baud: u32) -> u32 {
        let source = clock::peri_hz();
        let scaled = (u64::from(source) << 4) / u64::from(baud);
        let integer = (scaled >> 4) as u32;
        let fraction = (scaled & 0xf) as u32;
        lp_uart().clkdiv.write((fraction << 20) | (integer & 0xfff));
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
        let uart = lp_uart();
        if enabled {
            uart.conf0.set(1 << 12);
        } else {
            uart.conf0.clear(1 << 12);
        }
    }

    /// The raw `LP_UART_STATUS` word, for diagnostics.
    pub fn status_raw(&self) -> u32 {
        lp_uart().status.read()
    }

    /// Bytes waiting in the receive FIFO.
    pub fn buffered(&self) -> u32 {
        (lp_uart().status.read() >> LP_UART_STATUS_RX_CNT_SHIFT) & 0x1f
    }

    /// Bytes waiting to leave through the transmit FIFO.
    pub fn pending(&self) -> u32 {
        (lp_uart().status.read() >> LP_UART_STATUS_TX_CNT_SHIFT) & 0x1f
    }

    /// Writes one byte, waiting for room.
    pub fn write_byte(&mut self, byte: u8) {
        while self.pending() >= FIFO_HEADROOM {
            core::hint::spin_loop();
        }
        lp_uart().fifo.write(u32::from(byte));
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
        Some(lp_uart().fifo.read() as u8)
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
            *slot = lp_uart().fifo.read() as u8;
        }
        buf.len()
    }
}
