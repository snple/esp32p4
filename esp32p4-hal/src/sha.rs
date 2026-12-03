//! SHA accelerator (TRM chapter 30).
//!
//! The block hashes one 512- or 1024-bit block per trigger, in its "Typical
//! SHA" mode, and keeps the chaining value in `H_MEM` between blocks:
//!
//! - [`Sha::init`] opens the clock and releases the resets. The manual asks for
//!   the digital-signature, HMAC and ECDSA resets to come out too, because those
//!   blocks share resources with this one;
//! - [`Sha::digest`] hashes a whole message: it sets the mode, feeds every full
//!   block, appends the FIPS 180-4 padding and copies the digest out;
//! - [`Hasher`] does the same incrementally for messages that arrive in pieces,
//!   buffering the tail internally so the caller never sees the padding;
//! - [`Sha::block`] and [`Sha::finish`] are the raw steps, for callers that
//!   want to pad a message themselves (HMAC, for instance, hashes a 64- or
//!   128-byte pad and then the message).
//!
//! SHA-1, SHA-224, SHA-256, SHA-384, SHA-512, SHA-512/224 and SHA-512/256 are
//! wired up. SHA-512/*t* is not: it needs the initial hash computed at run time
//! (mode 7 turns the block into that calculator), which nothing here needs yet.
//!
//! # Byte order
//!
//! Both memories are byte-oriented: byte 0 of the block is byte 0 of `M_MEM0`,
//! and the state words read back byte-reversed relative to the numbers FIPS
//! 180-4 prints. The driver therefore loads and stores words with
//! `from_le_bytes` / `to_le_bytes`, which is exactly ESP-IDF's `sha_ll.h` on
//! this chip — its `HAL_SWAP32` lives in the ESP32-only copy. Measured on the
//! board: SHA-256 of `"abc"` leaves `bf1678ba` in `H_MEM0`, the first state word
//! `ba7816bf` with its bytes reversed. SHA-512's 64-bit words are split by the
//! hardware — high half in the even register, low half in the odd one — so a
//! plain 128-byte copy in and 64-byte copy out is correct for every mode.
//!
//! # One message at a time
//!
//! `H_MEM` holds the chaining value of the message being hashed, so two hashes
//! must not be interleaved through one `Sha`. The hardware supports
//! interleaving by saving and restoring `H_MEM` between blocks; this driver does
//! not expose that, and [`Hasher`] documents the same constraint.
//!
//! # What the board said
//!
//! The `sha` example checks 31 known answers taken from the host's
//! `hashlib`/OpenSSL: `"abc"` and the empty message for all seven modes, a
//! 1000-byte message for all seven, the lengths where the padding needs a second
//! block for both block sizes, and the same message fed to [`Hasher`] in 1-, 3-,
//! 7-, 64- and 129-byte pieces. All pass. 16 KB takes 2411 µs with SHA-256 and
//! 2116 µs with SHA-512 at the bootloader's 100 MHz CPU clock, and 1421/1224 µs
//! once the CPU is at 400 MHz: the block's clock follows the CPU's, but the
//! per-block cost is fixed enough that the throughput only rises by 1.7x.
//!
//! # Example
//!
//! ```ignore
//! let mut sha = Sha::init(dp.SHA, &dp.HP_SYS_CLKRST);
//! let mut digest = [0u8; MAX_DIGEST_BYTES];
//! assert_eq!(sha.digest(Hash::Sha256, b"abc", &mut digest), &EXPECTED[..]);
//! ```

use esp32p4_pac::{HP_SYS_CLKRST, SHA};

use crate::spin::spin_wait;

/// Longest digest any mode produces.
pub const MAX_DIGEST_BYTES: usize = 64;

/// Longest message block any mode consumes.
pub const MAX_BLOCK_BYTES: usize = 128;

/// The algorithm to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Hash {
    /// SHA-1, 20-byte digest, 64-byte blocks.
    Sha1,
    /// SHA-224.
    Sha224,
    /// SHA-256.
    Sha256,
    /// SHA-384, 48-byte digest, 128-byte blocks.
    Sha384,
    /// SHA-512.
    Sha512,
    /// SHA-512/224: the 512-bit state truncated to 28 bytes.
    Sha512_224,
    /// SHA-512/256.
    Sha512_256,
}

impl Hash {
    /// `SHA_MODE_REG` for this algorithm.
    pub const fn mode(self) -> u32 {
        match self {
            Self::Sha1 => 0,
            Self::Sha224 => 1,
            Self::Sha256 => 2,
            Self::Sha384 => 3,
            Self::Sha512 => 4,
            Self::Sha512_224 => 5,
            Self::Sha512_256 => 6,
        }
    }

    /// Bytes per message block.
    pub const fn block_bytes(self) -> usize {
        match self {
            Self::Sha1 | Self::Sha224 | Self::Sha256 => 64,
            _ => 128,
        }
    }

    /// Bytes in the digest, which is a truncation of the state the block holds.
    pub const fn digest_bytes(self) -> usize {
        match self {
            Self::Sha1 => 20,
            Self::Sha224 | Self::Sha512_224 => 28,
            Self::Sha256 | Self::Sha512_256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    /// 32-bit words of chaining value in `H_MEM`.
    pub const fn state_words(self) -> usize {
        match self {
            Self::Sha1 => 5,
            Self::Sha224 | Self::Sha256 => 8,
            _ => 16,
        }
    }
}

/// The SHA accelerator.
pub struct Sha {
    sha: SHA,
}

impl Sha {
    /// Opens the clock and releases the resets.
    ///
    /// The SHA reset is pulsed first, then the resets this block shares with the
    /// digital-signature, HMAC and ECDSA blocks are released — the manual is
    /// explicit that leaving any of them asserted holds SHA in reset.
    pub fn init(sha: SHA, clkrst: &HP_SYS_CLKRST) -> Self {
        clkrst.peri_clk_ctrl25.set_reg_crypto_sha_clk_en();
        clkrst.hp_rst_en2.set_reg_rst_en_sha();
        clkrst.hp_rst_en2.clr_reg_rst_en_sha();
        clkrst.hp_rst_en2.clr_reg_rst_en_crypto();
        clkrst.hp_rst_en2.clr_reg_rst_en_ds();
        clkrst.hp_rst_en2.clr_reg_rst_en_hmac();
        clkrst.hp_rst_en2.clr_reg_rst_en_ecdsa();
        Self { sha }
    }

    /// Obtains a handle without ownership checks.
    ///
    /// # Safety
    ///
    /// The caller must ensure the accelerator has been initialised and that no
    /// other hash is in flight.
    #[inline]
    pub unsafe fn steal() -> crate::Steal<Self> {
        crate::Steal(Self {
            sha: unsafe { SHA::steal() },
        })
    }

    /// The register block.
    #[inline]
    pub fn regs(&self) -> &esp32p4_pac::sha::RegisterBlock {
        &self.sha
    }

    /// Returns the PAC peripheral.
    #[inline]
    pub fn release(self) -> SHA {
        self.sha
    }

    /// Whether the block is busy with a block.
    pub fn busy(&self) -> bool {
        self.sha.busy.state()
    }

    /// The block's build date, as the hardware reports it.
    pub fn version(&self) -> u32 {
        self.sha.date.date()
    }

    /// Hashes `data` and returns the first [`Hash::digest_bytes`] bytes of `out`.
    ///
    /// Pads the message to a block boundary with the FIPS 180-4 rule (a `1` bit,
    /// zeros, then the bit length big-endian), so any length works.
    pub fn digest<'d>(
        &self,
        hash: Hash,
        data: &[u8],
        out: &'d mut [u8; MAX_DIGEST_BYTES],
    ) -> &'d [u8] {
        let mut hasher = Hasher::new(self, hash);
        hasher.update(data);
        hasher.finish(out)
    }

    /// Runs one message block.
    ///
    /// The first block is started with `SHA_START`, which uses the fixed initial
    /// hash; every later block continues from `H_MEM`. `block` must be exactly
    /// [`Hash::block_bytes`] long.
    pub fn block(&self, hash: Hash, block: &[u8], first: bool) {
        assert_eq!(
            block.len(),
            hash.block_bytes(),
            "a {:?} block is {} bytes",
            hash,
            hash.block_bytes()
        );
        if first {
            self.sha.mode.write_mode(hash.mode());
        }
        self.write_block(hash, block);
        if first {
            self.sha.start.trigger_start();
        } else {
            self.sha.r#continue.trigger_continue_();
        }
        spin_wait("sha block", || !self.busy());
    }

    /// Reads the chaining value out of `H_MEM`, big-endian per word.
    ///
    /// Returns the first [`Hash::digest_bytes`] bytes of `out`.
    pub fn finish<'d>(&self, hash: Hash, out: &'d mut [u8; MAX_DIGEST_BYTES]) -> &'d [u8] {
        spin_wait("sha idle", || !self.busy());
        for index in 0..hash.state_words() {
            let word = self.read_h_mem(index);
            out[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        &out[..hash.digest_bytes()]
    }

    /// Builds an incremental hasher.
    ///
    /// Only one hash may be in flight: the block's chaining value lives in
    /// `H_MEM`, so a second `Hasher` (or a [`Sha::digest`] call) from the same
    /// `Sha` would overwrite it.
    pub fn hasher(&self, hash: Hash) -> Hasher<'_> {
        Hasher::new(self, hash)
    }

    fn write_block(&self, hash: Hash, block: &[u8]) {
        let words = block.as_chunks::<4>().0;
        debug_assert_eq!(words.len(), hash.block_bytes() / 4);
        for (index, word) in words.iter().enumerate() {
            let value = u32::from_le_bytes(*word);
            // SAFETY: `M_MEM` is 32 words starting at `m_mem0`, and `index` is
            // bounded by the longest block this block accepts (128 bytes).
            unsafe { core::ptr::write_volatile(self.m_mem_ptr(index) as *mut u32, value) };
        }
    }

    fn read_h_mem(&self, index: usize) -> u32 {
        // SAFETY: `H_MEM` is 16 words starting at `h_mem0`; `index` is bounded by
        // [`Hash::state_words`], which is at most 16.
        unsafe { core::ptr::read_volatile(self.h_mem_ptr(index)) }
    }

    fn m_mem_ptr(&self, index: usize) -> *const u32 {
        debug_assert!(index < MAX_BLOCK_BYTES / 4);
        // SAFETY: the peripheral is mapped for the program's lifetime.
        unsafe { (core::ptr::addr_of!(self.regs().m_mem0) as *const u32).add(index) }
    }

    fn h_mem_ptr(&self, index: usize) -> *const u32 {
        debug_assert!(index < MAX_DIGEST_BYTES / 4);
        // SAFETY: the peripheral is mapped for the program's lifetime.
        unsafe { (core::ptr::addr_of!(self.regs().h_mem0) as *const u32).add(index) }
    }
}

/// Incremental hashing: feed it pieces of the message, then finish.
///
/// The tail of every piece is held back in a block-sized buffer until a whole
/// block is available, so padding is never the caller's problem.
pub struct Hasher<'a> {
    sha: &'a Sha,
    hash: Hash,
    buffer: [u8; MAX_BLOCK_BYTES],
    filled: usize,
    /// Message length in bits, as the padding needs it.
    bits: u64,
    started: bool,
}

impl<'a> Hasher<'a> {
    /// Starts a new message on `sha`.
    ///
    /// See [`Sha::hasher`] for the one-message-at-a-time rule.
    pub fn new(sha: &'a Sha, hash: Hash) -> Self {
        Self {
            sha,
            hash,
            buffer: [0; MAX_BLOCK_BYTES],
            filled: 0,
            bits: 0,
            started: false,
        }
    }

    /// The algorithm being run.
    pub fn hash(&self) -> Hash {
        self.hash
    }

    /// Adds `data` to the message.
    pub fn update(&mut self, mut data: &[u8]) {
        self.bits = self
            .bits
            .wrapping_add((data.len() as u64).wrapping_mul(8));
        let block_bytes = self.hash.block_bytes();
        while !data.is_empty() {
            let take = core::cmp::min(block_bytes - self.filled, data.len());
            self.buffer[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == block_bytes {
                self.sha
                    .block(self.hash, &self.buffer[..block_bytes], !self.started);
                self.started = true;
                self.filled = 0;
            }
        }
    }

    /// Pads what is left, hashes it and returns the digest.
    ///
    /// The padding is a `1` bit, zeros, and the message bit length: 8 bytes for
    /// the 64-byte-block modes, 16 for the 128-byte ones. It needs a second
    /// block whenever the tail does not leave room for the length.
    pub fn finish(mut self, out: &mut [u8; MAX_DIGEST_BYTES]) -> &[u8] {
        let block_bytes = self.hash.block_bytes();
        let length_bytes = if block_bytes == 64 { 8 } else { 16 };

        self.buffer[self.filled] = 0x80;
        for byte in &mut self.buffer[self.filled + 1..block_bytes] {
            *byte = 0;
        }
        self.filled += 1;
        if self.filled > block_bytes - length_bytes {
            self.sha
                .block(self.hash, &self.buffer[..block_bytes], !self.started);
            self.started = true;
            self.buffer = [0; MAX_BLOCK_BYTES];
        }
        self.buffer[block_bytes - 8..block_bytes].copy_from_slice(&self.bits.to_be_bytes());
        self.sha
            .block(self.hash, &self.buffer[..block_bytes], !self.started);
        self.sha.finish(self.hash, out)
    }
}
