//! ECDSA signature verification accelerator (TRM chapter 32).
//!
//! On this chip the block verifies signatures and nothing else: the register
//! manual lists a single working mode, `Signature Verify` (`WORK_MODE = 0`), and
//! the private key never enters the picture. Verification needs `z` (the hash,
//! truncated to the curve's bit length), the signature `(r, s)`, and the public
//! key `(Qx, Qy)`. All five are written by software, so **no eFuse key is
//! involved** - this is the one part of the security block that can be exercised
//! on a board whose fuses are untouched.
//!
//! The flow is the manual's five stages, driven entirely by `STATE`:
//!
//! 1. IDLE: write `CONF` (curve, `SOFTWARE_SET_Z`), then 1 to `START`;
//! 2. PREP: `STATE` is BUSY while the block prepares, then goes to LOAD;
//! 3. LOAD: write `Z`, `R`, `S`, `Qx`, `Qy`, then 1 to `LOAD_DONE`;
//! 4. PROC and POST: `STATE` is BUSY, then returns to IDLE;
//! 5. read `RESULT.OPERATION_RESULT`.
//!
//! # The revision 3 register map, again
//!
//! The operand memories are at `R = 0x3e0`, `S = 0x410`, `Z = 0x440`,
//! `Qx = 0x470`, `Qy = 0x4a0`, 48 bytes each - the manual's *latest* revision
//! prints this table, and ESP-IDF's `register/hw_ver3` agrees. The PAC was
//! generated from the older map (`r_mem` at `0xa00`, eight words), the same trap
//! as in [`ecc`](crate::ecc), so the memories are addressed by offset here. The
//! control registers (`CONF`, `START`, `STATE`, `RESULT`) kept their offsets, but
//! `CONF` did not keep its layout: revision 3 added `SOFTWARE_SET_K` at bit 4 and
//! pushed `SOFTWARE_SET_Z` to bit 5, so `CONF` is written as a raw word too.
//!
//! Curves are numbered as in the manual and in [`Curve`]: 0 = P-192, 1 = P-256,
//! 2 = P-384. P-384 needs the same revision 3.0 die the block itself needs.
//!
//! # What it borrows
//!
//! Every operation occupies the ECC accelerator and the MPI (RSA) memories, and
//! the block releases them by *resetting* them when it is done. Two consequences:
//! their clocks must be running before the first operation (this driver turns all
//! three on in [`Ecdsa::init`]), and register state does not survive a
//! verification - the `ecdsa` example writes `false` to `ECC.SECURITY_MODE` and
//! reads back the reset default `true` afterwards. Both drivers here rewrite their
//! `CONF` on every call, so an [`Ecc`](crate::ecc::Ecc) or
//! [`Rsa`](crate::rsa::Rsa) handle keeps working; code that keeps extra state in
//! those registers does not.
//!
//! # What the board said
//!
//! The `ecdsa` example verifies, on all three curves, one good signature and
//! eight broken ones (a flipped bit in `z`, in `r`, in `s`, the wrong public key,
//! `r = 0`, `s = 0`, `r = n`, `s = n`): 27 checks, all agreeing with the host's
//! own arithmetic. One verification takes 29.2 ms at P-192, 60.4 ms at P-256 and
//! 193.2 ms at P-384 with the CPU at 100 MHz.
//!
//! # Example
//!
//! ```ignore
//! let ecdsa = Ecdsa::init(dp.ECDSA, &dp.HP_SYS_CLKRST);
//! assert_eq!(ecdsa.verify(Curve::P256, &z, &r, &s, &qx, &qy), Some(true));
//! ```

use esp32p4_pac::{ECDSA, HP_SYS_CLKRST};

use crate::ecc::Curve;
use crate::spin::{SPIN_TIMEOUT, spin_wait, spin_wait_max};

/// `STATE` once an operation has finished and the block takes configuration.
const STATE_IDLE: u32 = 0;
/// `STATE` while the block waits for its operands.
const STATE_LOAD: u32 = 1;

/// Offsets of the operand memories, relative to the block's base.
const R_MEM: usize = 0x3e0;
const S_MEM: usize = 0x410;
const Z_MEM: usize = 0x440;
const QX_MEM: usize = 0x470;
const QY_MEM: usize = 0x4a0;

/// `CONF.SOFTWARE_SET_Z`: `z` comes from the block's own SHA interface when this
/// is clear, from the caller when it is set.
const CONF_SOFTWARE_SET_Z: u32 = 1 << 5;
/// `START.START`.
const START: u32 = 1 << 0;
/// `START.LOAD_DONE`.
const START_LOAD_DONE: u32 = 1 << 1;

/// The ECDSA signature verifier.
pub struct Ecdsa {
    ecdsa: ECDSA,
}

impl Ecdsa {
    /// Opens the clocks and releases the resets.
    ///
    /// ECDSA borrows the ECC accelerator and the MPI memories for the length of
    /// every operation, so the ECC and RSA clocks have to run as well and their
    /// resets have to be out - a held sub-block keeps ECDSA in reset.
    pub fn init(ecdsa: ECDSA, clkrst: &HP_SYS_CLKRST) -> Self {
        clkrst.peri_clk_ctrl25.set_reg_crypto_ecdsa_clk_en();
        clkrst.peri_clk_ctrl25.set_reg_crypto_ecc_clk_en();
        clkrst.peri_clk_ctrl25.set_reg_crypto_rsa_clk_en();

        clkrst.hp_rst_en2.set_reg_rst_en_ecdsa();
        clkrst.hp_rst_en2.clr_reg_rst_en_ecdsa();
        clkrst.hp_rst_en2.clr_reg_rst_en_crypto();
        clkrst.hp_rst_en2.clr_reg_rst_en_ecc();
        clkrst.hp_rst_en2.clr_reg_rst_en_rsa();

        let this = Self { ecdsa };
        spin_wait("ecdsa reset", || this.state() == STATE_IDLE);
        this
    }

    /// The underlying register block.
    pub fn regs(&self) -> &esp32p4_pac::ecdsa::RegisterBlock {
        &self.ecdsa
    }

    /// Gives the peripheral back.
    pub fn release(self) -> ECDSA {
        self.ecdsa
    }

    /// Whether `(r, s)` is a valid signature of `z` under `(qx, qy)`.
    ///
    /// `None` when an operand is shorter than the curve needs - six limbs for
    /// P-192, eight for P-256, twelve for P-384. `Some(false)` is what a wrong
    /// signature produces, and it is also what the block answers for `r` or `s`
    /// of zero and for values at or above the curve order; the caller does not
    /// have to range-check them first.
    ///
    /// `z` is the hash reduced to the curve's bit length: the leftmost `Ln` bits
    /// of the digest, in little-endian limbs like everything else here.
    pub fn verify(
        &self,
        curve: Curve,
        z: &[u32],
        r: &[u32],
        s: &[u32],
        qx: &[u32],
        qy: &[u32],
    ) -> Option<bool> {
        let words = curve.words();
        if z.len() < words
            || r.len() < words
            || s.len() < words
            || qx.len() < words
            || qy.len() < words
        {
            return None;
        }

        // `CONF` only accepts writes in IDLE, which the previous operation's wait
        // guarantees.
        self.ecdsa
            .conf
            .write_bits((curve.field() << 2) | CONF_SOFTWARE_SET_Z);
        self.ecdsa.start.write_bits(START);
        spin_wait("ecdsa prep", || self.state() == STATE_LOAD);

        self.write_words(Z_MEM, &z[..words]);
        self.write_words(R_MEM, &r[..words]);
        self.write_words(S_MEM, &s[..words]);
        self.write_words(QX_MEM, &qx[..words]);
        self.write_words(QY_MEM, &qy[..words]);

        self.ecdsa.start.write_bits(START_LOAD_DONE);
        // A P-384 verification is two constant-time multiplications, so the
        // generic spin bound is too tight; this follows the RSA driver, which
        // gives its slowest operation 64x.
        spin_wait_max(64 * SPIN_TIMEOUT, "ecdsa verify", || {
            self.state() == STATE_IDLE
        });

        Some(self.ecdsa.result.read_bits() & 1 != 0)
    }

    fn state(&self) -> u32 {
        self.ecdsa.state.read_bits() & 3
    }

    /// Writes limbs into one of the operand memories.
    fn write_words(&self, offset: usize, words: &[u32]) {
        for (index, word) in words.iter().enumerate() {
            // SAFETY: `offset` is one of the memory bases above, and the callers
            // bound `words` to the curve's twelve limbs, which keeps the write
            // inside that memory's 48 bytes.
            unsafe {
                core::ptr::write_volatile(
                    (ECDSA::PTR as *mut u8)
                        .add(offset + index * 4)
                        .cast::<u32>(),
                    *word,
                );
            }
        }
    }
}
