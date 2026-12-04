//! RSA accelerator (TRM chapter 30).
//!
//! The block does big-number arithmetic over 32-bit limbs; three operations are
//! wired up here:
//!
//! - [`Rsa::multiply`] — `Z = X * Y`, the product twice as long as the operands;
//! - [`Rsa::mod_multiply`] — `Z = X * Y mod M`;
//! - [`Rsa::exp_mod`] — `Z = X ^ Y mod M`, the one an RSA private operation
//!   really needs.
//!
//! The two modular operations are Montgomery multiplications, so the manual asks
//! for two parameters that the block cannot produce itself: `r = R^2 mod M` with
//! `R = 2^(32n)`, and `M' = -M^-1 mod 2^32`. Both are computed in software by
//! [`montgomery`] — a few thousand modular doublings for `r`, five Newton steps
//! for `M'` — and the result comes back as plain `X ^ Y mod M`, no Montgomery
//! conversion on either side.
//!
//! All operands of one operation have the same length: `n` 32-bit words, written
//! to `MODE` as `n - 1`. The modular operations take up to [`MAX_WORDS`] words
//! (4096 bits), the plain multiplication up to [`MULT_MAX_WORDS`] (2048 bits)
//! because its result is twice as long. Limbs are little-endian: word 0 is the
//! least significant, which is also how the memories are laid out.
//!
//! A modular operation needs an odd modulus and a base below it. ESP-IDF reduces
//! the base with mbedtls first; this driver has no division, so it refuses the
//! input instead of guessing what the block does with it.
//!
//! # Waiting
//!
//! `QUERY_IDLE` reads 0 while the block works and 1 when it is done, so every
//! operation here polls it through [`spin_wait`] and clears `INT_CLR` afterwards.
//! The block's interrupt stays masked: nothing in this HAL needs it.
//!
//! # What the board said
//!
//! The `rsa` example checks modexp at 1024, 2048 and 4096 bits, a modular
//! multiplication and a plain multiplication against expectations from the
//! host's `pow()`/integer arithmetic: all five pass. With the boot clock at
//! 100 MHz they take 10.3 ms, 1.34 s, 10.4 s, 28 ms and 0.21 ms; the 2048-bit
//! exponentiation still takes 1.32 s with the CPU at 400 MHz, so the block's own
//! clock - not the CPU's - is the limit.
//!
//! SEARCH is what makes a public exponent cheap: the same 1024-bit
//! exponentiation takes 178 ms without it and 10 ms with it. Constant time
//! costs 33% on top (1.34 s against 1.01 s) and is the default.
//!
//! # Example
//!
//! ```ignore
//! let rsa = Rsa::init(dp.RSA, &dp.HP_SYS_CLKRST);
//! let mut result = [0u32; 64];
//! assert!(rsa.exp_mod(&base, &exponent, &modulus, &mut result));
//! ```

use esp32p4_pac::{HP_SYS_CLKRST, RSA, rsa};

use crate::spin::{SPIN_TIMEOUT, spin_wait, spin_wait_max};

/// Words in one modular operand: 128 words is the block's 4096-bit maximum.
pub const MAX_WORDS: usize = 128;
/// Words in one operand of a plain multiplication, whose product fills two.
pub const MULT_MAX_WORDS: usize = 64;

/// Offsets of the operand memories inside the block.
const M_MEM: usize = 0x000;
const Z_MEM: usize = 0x200;
const Y_MEM: usize = 0x400;
const X_MEM: usize = 0x600;

/// The RSA accelerator.
pub struct Rsa {
    rsa: RSA,
}

impl Rsa {
    /// Opens the block's clock and releases it from reset.
    ///
    /// The digital-signature and ECDSA blocks sit in the same cluster and keep
    /// the accelerator in reset while they are held, so their resets come out
    /// too. Afterwards the operand memories need initialising, which
    /// `QUERY_CLEAN` reports: 0 while it runs, 1 when it is done.
    pub fn init(rsa: RSA, clkrst: &HP_SYS_CLKRST) -> Self {
        clkrst.peri_clk_ctrl25.set_reg_crypto_rsa_clk_en();
        clkrst.hp_rst_en2.set_reg_rst_en_rsa();
        clkrst.hp_rst_en2.clr_reg_rst_en_rsa();
        clkrst.hp_rst_en2.clr_reg_rst_en_crypto();
        clkrst.hp_rst_en2.clr_reg_rst_en_ds();
        clkrst.hp_rst_en2.clr_reg_rst_en_ecdsa();

        let this = Self { rsa };
        this.rsa.int_ena.write_bits(0);
        this.rsa.int_clr.write_bits(1);
        spin_wait("rsa memory init", || this.rsa.query_clean.read_bits() != 0);
        this
    }

    /// The underlying register block.
    pub fn regs(&self) -> &rsa::RegisterBlock {
        &self.rsa
    }

    /// Gives the peripheral back.
    pub fn release(self) -> RSA {
        self.rsa
    }

    /// `Z = X * Y`, with every operand `n` words long.
    ///
    /// `out` receives `2 * n` words and its length is returned. The second
    /// operand goes into the upper half of the result memory, which is what the
    /// manual describes; the block leaves it there and writes the product over
    /// both halves.
    pub fn multiply(&self, x: &[u32], y: &[u32], out: &mut [u32]) -> Option<usize> {
        let words = x.len();
        if words == 0 || words > MULT_MAX_WORDS || y.len() != words || out.len() < 2 * words {
            return None;
        }

        self.rsa.mode.write_bits(2 * words as u32 - 1);
        self.write_words(X_MEM, x);
        self.write_words(Z_MEM + words * 4, y);
        self.run(|| self.rsa.set_start_mult.write_bits(1));
        self.read_words(Z_MEM, &mut out[..2 * words]);
        Some(2 * words)
    }

    /// `Z = X * Y mod M`, with every operand `n` words long.
    ///
    /// Returns `false` for a length the block cannot take, an even modulus, or a
    /// base that is not below the modulus.
    pub fn mod_multiply(&self, x: &[u32], y: &[u32], m: &[u32], out: &mut [u32]) -> bool {
        let Some(words) = self.check_operands(x, y, m, out) else {
            return false;
        };

        let mut r = [0u32; MAX_WORDS];
        let m_prime = montgomery(m, &mut r[..words]);
        self.rsa.m_prime.write_bits(m_prime);
        self.rsa.mode.write_bits(words as u32 - 1);
        self.write_words(M_MEM, m);
        self.write_words(X_MEM, x);
        self.write_words(Y_MEM, y);
        self.write_words(Z_MEM, &r[..words]);
        self.run(|| self.rsa.set_start_modmult.write_bits(1));
        self.read_words(Z_MEM, &mut out[..words]);
        true
    }

    /// `Z = X ^ Y mod M`, with every operand `n` words long.
    ///
    /// Returns `false` on the same inputs [`mod_multiply`](Self::mod_multiply)
    /// refuses.
    pub fn exp_mod(&self, x: &[u32], y: &[u32], m: &[u32], out: &mut [u32]) -> bool {
        let Some(words) = self.check_operands(x, y, m, out) else {
            return false;
        };

        let mut r = [0u32; MAX_WORDS];
        let m_prime = montgomery(m, &mut r[..words]);
        self.rsa.m_prime.write_bits(m_prime);
        self.rsa.mode.write_bits(words as u32 - 1);
        self.write_words(M_MEM, m);
        self.write_words(X_MEM, x);
        self.write_words(Y_MEM, y);
        self.write_words(Z_MEM, &r[..words]);
        // The block walks the exponent's limbs from the top down, so a 17-bit
        // public exponent stored in 32 words would cost 32 words of work.
        // SEARCH skips the zero bits above the highest one set - the same
        // suggestion ESP-IDF's MPI driver makes - and is turned off again right
        // after the start so later operations are unaffected.
        self.rsa.search_pos.write_bits(top_bit(y).unwrap_or(0));
        self.rsa.search_enable.write_bits(1);
        self.run(|| self.rsa.set_start_modexp.write_bits(1));
        self.rsa.search_enable.write_bits(0);
        self.read_words(Z_MEM, &mut out[..words]);
        true
    }

    /// Turns the constant-time mode on or off.
    ///
    /// It is on by default, which is the manual's reset value: the block then
    /// takes the same time regardless of the exponent's zero bits. Writing
    /// `false` enables the manual's acceleration option - faster, but the
    /// timing follows the exponent, which a side channel can see. ESP-IDF's MPI
    /// driver takes the fast path.
    pub fn set_constant_time(&self, constant: bool) {
        self.rsa.constant_time.write_bits(u32::from(constant));
    }

    /// The length in words, provided this is an operation the block can do.
    fn check_operands(&self, x: &[u32], y: &[u32], m: &[u32], out: &[u32]) -> Option<usize> {
        let words = m.len();
        if words == 0
            || words > MAX_WORDS
            || x.len() != words
            || y.len() != words
            || out.len() < words
        {
            return None;
        }
        // Montgomery needs an odd modulus, and the base has to be reduced.
        if m[0] & 1 == 0 || !less_than(x, m) {
            return None;
        }
        Some(words)
    }

    /// Starts an operation and waits for the block to go idle again.
    ///
    /// The wait is bounded but generous: an exponentiation takes time in
    /// proportion to the operand length - a 4096-bit one runs into seconds at
    /// the bootloader's 100 MHz - so the bound only catches a block that never
    /// finishes at all.
    fn run(&self, start: impl FnOnce()) {
        // A pending flag from the previous operation would let the poll below
        // return before this one has started.
        self.rsa.int_clr.write_bits(1);
        start();
        // The block takes a few cycles to report itself busy; without this
        // breather the first poll can still see the idle state and hand back a
        // half-written result.
        for _ in 0..64 {
            core::hint::spin_loop();
        }
        spin_wait_max(64 * SPIN_TIMEOUT, "rsa operation", || {
            self.rsa.query_idle.read_bits() != 0
        });
        self.rsa.int_clr.write_bits(1);
    }

    /// Writes limbs into one of the operand memories.
    fn write_words(&self, offset: usize, words: &[u32]) {
        for (index, word) in words.iter().enumerate() {
            // SAFETY: `offset` is one of the memory bases above and the callers
            // bound `words` to 128 limbs, so the write stays inside the block.
            unsafe {
                core::ptr::write_volatile(
                    (RSA::PTR as *mut u8).add(offset + index * 4).cast::<u32>(),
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
                core::ptr::read_volatile((RSA::PTR as *const u8).add(offset + index * 4).cast())
            };
        }
    }
}

/// The two parameters a Montgomery multiplication needs.
///
/// Writes `r = R^2 mod m` (`R = 2^(32 * m.len())`) into `r`, which must be as
/// long as `m`, and returns `M' = -m^-1 mod 2^32`.
///
/// `m` has to be odd: the inverse of an even number does not exist modulo
/// `2^32`, which is also why RSA moduli are odd.
///
/// `r` is built by doubling `1` one bit at a time, `64n` times — the manual's
/// definition of `R^2 mod m` with `R = 2^(32n)`. That is a few thousand passes
/// over the modulus, cheap next to the exponentiation itself.
pub fn montgomery(m: &[u32], r: &mut [u32]) -> u32 {
    debug_assert_eq!(m.len(), r.len());
    debug_assert!(m[0] & 1 == 1);

    // Newton's iteration doubles the number of correct low bits each step: 1,
    // 2, 4, 8, 16, 32, so five steps settle a 32-bit inverse.
    let mut inverse = 1u32;
    for _ in 0..5 {
        inverse = inverse.wrapping_mul(2u32.wrapping_sub(m[0].wrapping_mul(inverse)));
    }
    let m_prime = inverse.wrapping_neg();

    r.fill(0);
    r[0] = 1;
    for _ in 0..64 * m.len() {
        double_mod(r, m);
    }
    m_prime
}

/// `value = (value * 2) mod modulus`, with `value` already below the modulus.
fn double_mod(value: &mut [u32], modulus: &[u32]) {
    let mut carry = 0u32;
    for word in value.iter_mut() {
        let next = *word >> 31;
        *word = (*word << 1) | carry;
        carry = next;
    }
    // Below twice the modulus now, so one subtraction is enough; the bit that
    // fell off the top is a `2^(32n)` term, which also exceeds any modulus that
    // fits in `n` words.
    if carry != 0 || !less_than(value, modulus) {
        subtract(value, modulus);
    }
}

/// Bit index of the highest set bit in `value`, or `None` when it is zero.
fn top_bit(value: &[u32]) -> Option<u32> {
    value.iter().rposition(|word| *word != 0).map(|index| {
        let word = value[index];
        index as u32 * 32 + (31 - word.leading_zeros())
    })
}

/// Whether `a < b` for equally long little-endian limb slices.
fn less_than(a: &[u32], b: &[u32]) -> bool {
    for index in (0..a.len()).rev() {
        if a[index] != b[index] {
            return a[index] < b[index];
        }
    }
    false
}

/// `a -= b`, in place; a borrow out of the top is dropped.
fn subtract(a: &mut [u32], b: &[u32]) {
    let mut borrow = 0u64;
    for index in 0..a.len() {
        let difference = (a[index] as u64)
            .wrapping_sub(b[index] as u64)
            .wrapping_sub(borrow);
        a[index] = difference as u32;
        borrow = (difference >> 63) & 1;
    }
}
