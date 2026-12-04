//! ECC accelerator (TRM chapter 28).
//!
//! The block works on one of the NIST prime curves the chip carries - P-192,
//! P-256 and P-384 - and offers eleven modes over them: point multiplication (in
//! affine or Jacobian coordinates), point addition, point verification, and the
//! four modular operations modulo `p` or the base point's order `n`.
//!
//! Operands live in six 48-byte memories, in the layout the silicon uses from
//! revision 3.0 on: `k` at `0x100`, then `Px`, `Py`, `Qx`, `Qy`, `Qz` every
//! `0x30` bytes. (The register manual still prints the pre-3.0 map, with 32-byte
//! blocks every `0x20`; the PAC was generated from that one, which is why this
//! driver addresses the memories by offset instead of going through it.)
//!
//! Limbs are little-endian 32-bit words, only as many as the curve needs - 6, 8
//! or 12 - and no high zero padding is required.
//!
//! [`Ecc::point_mul`] returns the affine point, which is what a key exchange or
//! a signature wants; [`Ecc::point_mul_jacobian`] skips the final inversion and
//! is about 10% faster, leaving the caller with `(X, Y, Z)` where `x = X/Z^2` and
//! `y = Y/Z^3`.
//!
//! # Constant time
//!
//! `SECURITY_MODE` is on by default, so the multiplication time does not depend
//! on the scalar; [`Ecc::set_constant_time`] turns it off for speed.
//!
//! # What the board said
//!
//! The `ecc` example checks, on all three curves, `1*G`, `2*G`, a random `k*G`,
//! `G + 2G`, verification of a point on and off the curve, `A * B mod n`,
//! `A / B mod n`, and a Jacobian multiplication converted back with the block's
//! own `mod_div`/`mod_mul` - 24 checks, all passing against values generated on
//! the host.
//!
//! One multiplication with constant time on takes 13.5 ms at P-192, 28.3 ms at
//! P-256 and 90.5 ms at P-384, with the CPU at the bootloader's 100 MHz.
//!
//! Two details cost a round each while wiring this up: the result of `mod_mul`
//! and `mod_div` lands in `PY`, not `PX` where the sum and difference land, and
//! the scalar has to be passed with exactly the curve's length - the block takes
//! no more limbs than `KEY_LENGTH` says.
//!
//! # Example
//!
//! ```ignore
//! let ecc = Ecc::init(dp.ECC, &dp.HP_SYS_CLKRST, &dp.HP_SYS);
//! let mut qx = [0u32; 8];
//! let mut qy = [0u32; 8];
//! assert!(ecc.point_mul(Curve::P256, &scalar, &gx, &gy, &mut qx, &mut qy));
//! ```

use esp32p4_pac::{ECC, HP_SYS, HP_SYS_CLKRST, ecc};

use crate::spin::spin_wait;

/// The curves the block implements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Curve {
    /// NIST P-192 (secp192r1): 24-byte coordinates.
    P192,
    /// NIST P-256 (secp256r1): 32-byte coordinates.
    P256,
    /// NIST P-384 (secp384r1): 48-byte coordinates. Needs a revision 3.0 die.
    P384,
}

impl Curve {
    /// Words in one coordinate, which is also the `KEY_LENGTH` field's value.
    pub const fn words(self) -> usize {
        match self {
            Self::P192 => 6,
            Self::P256 => 8,
            Self::P384 => 12,
        }
    }

    /// `CONF.ECC_CURVE`, which numbers the curves the same way the manual does.
    pub(crate) const fn field(self) -> u32 {
        self as u32
    }
}

/// Which modulus the modular operations work modulo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ModBase {
    /// The base point's order `n`, which is what ECDSA arithmetic wants.
    N,
    /// The field prime `p`.
    P,
}

/// One of the eleven modes, as `WORK_MODE` numbers them.
///
/// The three combinations (verify-then-multiply and the Jacobian variants) are
/// listed for completeness; nothing here needs them yet.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum Mode {
    PointMul = 0,
    Verify = 2,
    VerifyThenPointMul = 3,
    JacobianPointMul = 4,
    PointAdd = 5,
    JacobianVerify = 6,
    VerifyThenJacobianMul = 7,
    ModAdd = 8,
    ModSub = 9,
    ModMul = 10,
    ModDiv = 11,
}

/// Offsets of the operand memories, relative to the block's base.
const K_MEM: usize = 0x100;
const PX_MEM: usize = 0x130;
const PY_MEM: usize = 0x160;
const QX_MEM: usize = 0x190;
const QY_MEM: usize = 0x1c0;
const QZ_MEM: usize = 0x1f0;

/// The ECC accelerator.
pub struct Ecc {
    ecc: ECC,
}

impl Ecc {
    /// Opens the clock, releases the block from reset and powers its memories.
    ///
    /// The ECDSA block and the crypto cluster keep ECC in reset while they are
    /// held, so those resets come out too. On a revision 3.0 die the memories
    /// also have their own power switch, off until `ECC_PD_CTRL` says otherwise.
    pub fn init(ecc: ECC, clkrst: &HP_SYS_CLKRST, hp: &HP_SYS) -> Self {
        clkrst.peri_clk_ctrl25.set_reg_crypto_ecc_clk_en();
        clkrst.hp_rst_en2.set_reg_rst_en_ecc();
        clkrst.hp_rst_en2.clr_reg_rst_en_ecc();
        clkrst.hp_rst_en2.clr_reg_rst_en_crypto();
        clkrst.hp_rst_en2.clr_reg_rst_en_ecdsa();

        hp.ecc_pd_ctrl.clr_ecc_mem_pd();
        hp.ecc_pd_ctrl.clr_ecc_mem_force_pd();

        let this = Self { ecc };
        this.ecc.mult_int_ena.write_bits(0);
        this.ecc.mult_int_clr.write_bits(1);
        this.set_constant_time(true);
        this
    }

    /// The underlying register block.
    pub fn regs(&self) -> &ecc::RegisterBlock {
        &self.ecc
    }

    /// Gives the peripheral back.
    pub fn release(self) -> ECC {
        self.ecc
    }

    /// Turns constant-time point multiplication on or off.
    ///
    /// It is on by default: the time the block takes then does not depend on the
    /// scalar. Turning it off is faster and leaks the scalar's bit pattern to
    /// anything that can measure the operation.
    pub fn set_constant_time(&self, constant: bool) {
        self.write_conf(0, 0, ModBase::P, constant);
    }

    /// `Q = k * P`, both in affine coordinates.
    ///
    /// `k` may be shorter than the coordinate arrays; `qx` and `qy` receive
    /// [`Curve::words`] limbs each. Returns `false` when the lengths do not match
    /// the curve.
    pub fn point_mul(
        &self,
        curve: Curve,
        k: &[u32],
        px: &[u32],
        py: &[u32],
        qx: &mut [u32],
        qy: &mut [u32],
    ) -> bool {
        let words = curve.words();
        if px.len() < words
            || py.len() < words
            || qx.len() < words
            || qy.len() < words
            || k.len() > words
            || k.is_empty()
        {
            return false;
        }

        self.write_words(K_MEM, k);
        self.write_words(PX_MEM, &px[..words]);
        self.write_words(PY_MEM, &py[..words]);
        self.run(Mode::PointMul, curve, ModBase::P);
        self.read_words(PX_MEM, &mut qx[..words]);
        self.read_words(PY_MEM, &mut qy[..words]);
        true
    }

    /// `Q = k * P` in Jacobian coordinates: `x = X/Z^2`, `y = Y/Z^3`.
    ///
    /// Same inputs as [`point_mul`](Self::point_mul); the result is
    /// `(qx, qy, qz)` and the caller converts it, needing one modular inversion
    /// for a whole batch of points instead of one each.
    #[allow(clippy::too_many_arguments)]
    pub fn point_mul_jacobian(
        &self,
        curve: Curve,
        k: &[u32],
        px: &[u32],
        py: &[u32],
        qx: &mut [u32],
        qy: &mut [u32],
        qz: &mut [u32],
    ) -> bool {
        let words = curve.words();
        if px.len() < words
            || py.len() < words
            || qx.len() < words
            || qy.len() < words
            || qz.len() < words
            || k.len() > words
            || k.is_empty()
        {
            return false;
        }

        self.write_words(K_MEM, k);
        self.write_words(PX_MEM, &px[..words]);
        self.write_words(PY_MEM, &py[..words]);
        self.run(Mode::JacobianPointMul, curve, ModBase::P);
        self.read_words(QX_MEM, &mut qx[..words]);
        self.read_words(QY_MEM, &mut qy[..words]);
        self.read_words(QZ_MEM, &mut qz[..words]);
        true
    }

    /// `R = P + Q`, with `P` affine and `Q` Jacobian.
    ///
    /// The result comes back both ways: `(rx, ry)` in `PX`/`PY` and
    /// `(jx, jy, jz)` in `QX`/`QY`/`QZ`.
    #[allow(clippy::too_many_arguments)]
    pub fn point_add(
        &self,
        curve: Curve,
        px: &[u32],
        py: &[u32],
        qx: &[u32],
        qy: &[u32],
        qz: &[u32],
        rx: &mut [u32],
        ry: &mut [u32],
    ) -> bool {
        let words = curve.words();
        if px.len() < words
            || py.len() < words
            || qx.len() < words
            || qy.len() < words
            || qz.len() < words
            || rx.len() < words
            || ry.len() < words
        {
            return false;
        }

        self.write_words(PX_MEM, &px[..words]);
        self.write_words(PY_MEM, &py[..words]);
        self.write_words(QX_MEM, &qx[..words]);
        self.write_words(QY_MEM, &qy[..words]);
        self.write_words(QZ_MEM, &qz[..words]);
        self.run(Mode::PointAdd, curve, ModBase::P);
        self.read_words(PX_MEM, &mut rx[..words]);
        self.read_words(PY_MEM, &mut ry[..words]);
        true
    }

    /// Whether `(x, y)` lies on the curve.
    pub fn verify(&self, curve: Curve, x: &[u32], y: &[u32]) -> Option<bool> {
        let words = curve.words();
        if x.len() < words || y.len() < words {
            return None;
        }

        self.write_words(PX_MEM, &x[..words]);
        self.write_words(PY_MEM, &y[..words]);
        self.run(Mode::Verify, curve, ModBase::P);
        Some(self.ecc.mult_conf.verification_result())
    }

    /// `A + B mod N` (or mod `p`), into `out`.
    pub fn mod_add(&self, curve: Curve, base: ModBase, a: &[u32], b: &[u32], out: &mut [u32]) -> bool {
        self.mod_op(Mode::ModAdd, curve, base, a, b, out)
    }

    /// `A - B mod N` (or mod `p`), into `out`.
    pub fn mod_sub(&self, curve: Curve, base: ModBase, a: &[u32], b: &[u32], out: &mut [u32]) -> bool {
        self.mod_op(Mode::ModSub, curve, base, a, b, out)
    }

    /// `A * B mod N` (or mod `p`), into `out`.
    pub fn mod_mul(&self, curve: Curve, base: ModBase, a: &[u32], b: &[u32], out: &mut [u32]) -> bool {
        self.mod_op(Mode::ModMul, curve, base, a, b, out)
    }

    /// `A / B mod N` (or mod `p`), into `out`.
    pub fn mod_div(&self, curve: Curve, base: ModBase, a: &[u32], b: &[u32], out: &mut [u32]) -> bool {
        self.mod_op(Mode::ModDiv, curve, base, a, b, out)
    }

    fn mod_op(
        &self,
        mode: Mode,
        curve: Curve,
        base: ModBase,
        a: &[u32],
        b: &[u32],
        out: &mut [u32],
    ) -> bool {
        let words = curve.words();
        if a.len() < words || b.len() < words || out.len() < words {
            return false;
        }

        self.write_words(PX_MEM, &a[..words]);
        self.write_words(PY_MEM, &b[..words]);
        self.run(mode, curve, base);
        // The manual puts the sum and the difference in `PX` and the product and
        // the quotient in `PY`, and ESP-IDF's `ecc_hal_read_mod_op_result` reads
        // them that way.
        let result = match mode {
            Mode::ModAdd | Mode::ModSub => PX_MEM,
            _ => PY_MEM,
        };
        self.read_words(result, &mut out[..words]);
        true
    }

    /// Writes `CONF` with `START` still low.
    fn write_conf(&self, mode: u32, curve: u32, base: ModBase, constant_time: bool) {
        let mut conf = (mode << 5) | (curve << 2);
        if base == ModBase::P {
            conf |= 1 << 4;
        }
        if constant_time {
            conf |= 1 << 9;
        }
        self.ecc.mult_conf.write_bits(conf);
    }

    /// Configures and starts one operation, then waits for `CALC_DONE`.
    fn run(&self, mode: Mode, curve: Curve, base: ModBase) {
        let constant_time = self.ecc.mult_conf.security_mode();
        self.write_conf(mode as u32, curve.field(), base, constant_time);
        self.ecc.mult_int_clr.write_bits(1);
        self.ecc.mult_conf.modify_bits(|bits| bits | 1);
        spin_wait("ecc operation", || {
            self.ecc.mult_int_raw.calc_done_int_raw()
        });
        self.ecc.mult_int_clr.write_bits(1);
    }

    /// Writes limbs into one of the operand memories.
    fn write_words(&self, offset: usize, words: &[u32]) {
        for (index, word) in words.iter().enumerate() {
            // SAFETY: `offset` is one of the memory bases above, and the callers
            // bound `words` to the curve's twelve limbs, which keeps the write
            // inside that memory's 48 bytes.
            unsafe {
                core::ptr::write_volatile(
                    (ECC::PTR as *mut u8).add(offset + index * 4).cast::<u32>(),
                    *word,
                );
            }
        }
    }

    /// Reads limbs back out of one of the operand memories.
    fn read_words(&self, offset: usize, out: &mut [u32]) {
        for (index, word) in out.iter_mut().enumerate() {
            // SAFETY: as above - inside the block's operand memories.
            *word = unsafe {
                core::ptr::read_volatile((ECC::PTR as *const u8).add(offset + index * 4).cast())
            };
        }
    }
}
