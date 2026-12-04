//! HMAC, computed on the SHA accelerator.
//!
//! The HMAC block (TRM chapter 28) cannot be used on a board whose eFuse is
//! untouched: it has no register to write a key into, only `SET_PARA_KEY`, which
//! names the eFuse block to read the key from. So this is HMAC over
//! [`Sha`](crate::sha::Sha) instead - the same two-pass construction
//! (`H((K ^ opad) || H((K ^ ipad) || message))`) an HMAC block would perform, and
//! the reference the block can be checked against once a key is burned.
//!
//! Keys longer than a block are hashed first, as RFC 2104 requires, and a short
//! key is zero-padded to the block - the hash's block, not the digest's, which is
//! 64 bytes for SHA-1/224/256 and 128 for the SHA-384/512 family.
//!
//! [`Sha`] holds one message's chaining value at a time, so an [`Hmac`] must be
//! finished before another hash starts on the same accelerator.
//!
//! # What the board said
//!
//! The `hmac` example runs all seven RFC 4231 test cases with all five hashes it
//! covers - 35 known answers - and feeds one of them through [`Hmac::update`] in
//! 1-, 3-, 7- and 64-byte pieces to check the buffering: all pass.
//!
//! # Example
//!
//! ```ignore
//! let sha = Sha::init(dp.SHA, &dp.HP_SYS_CLKRST);
//! let mut hmac = Hmac::new(&sha, Hash::Sha256, b"key");
//! hmac.update(b"message");
//! let mut digest = [0u8; MAX_DIGEST_BYTES];
//! assert_eq!(hmac.finish(&mut digest), &EXPECTED[..]);
//! ```

use crate::sha::{Hash, Hasher, MAX_BLOCK_BYTES, MAX_DIGEST_BYTES, Sha};

/// The inner pad byte of RFC 2104.
const IPAD: u8 = 0x36;
/// The outer pad byte.
const OPAD: u8 = 0x5c;

/// An HMAC in progress.
pub struct Hmac<'a> {
    sha: &'a Sha,
    hash: Hash,
    opad: [u8; MAX_BLOCK_BYTES],
    block_len: usize,
    inner: Hasher<'a>,
}

impl<'a> Hmac<'a> {
    /// Starts an HMAC with `key` under `hash`.
    pub fn new(sha: &'a Sha, hash: Hash, key: &[u8]) -> Self {
        let block_len = hash.block_bytes();

        let mut block = [0u8; MAX_BLOCK_BYTES];
        if key.len() > block_len {
            let mut digest = [0u8; MAX_DIGEST_BYTES];
            let hashed = sha.digest(hash, key, &mut digest).len();
            block[..hashed].copy_from_slice(&digest[..hashed]);
        } else {
            block[..key.len()].copy_from_slice(key);
        }

        let mut ipad = [0u8; MAX_BLOCK_BYTES];
        let mut opad = [0u8; MAX_BLOCK_BYTES];
        for index in 0..block_len {
            ipad[index] = block[index] ^ IPAD;
            opad[index] = block[index] ^ OPAD;
        }

        let mut inner = sha.hasher(hash);
        inner.update(&ipad[..block_len]);
        Self {
            sha,
            hash,
            opad,
            block_len,
            inner,
        }
    }

    /// The algorithm being run.
    pub fn hash(&self) -> Hash {
        self.hash
    }

    /// Adds `data` to the message.
    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    /// Finishes the HMAC and returns the first [`Hash::digest_bytes`] of `out`.
    pub fn finish(self, out: &mut [u8; MAX_DIGEST_BYTES]) -> &[u8] {
        let mut inner_digest = [0u8; MAX_DIGEST_BYTES];
        let inner_len = self.inner.finish(&mut inner_digest).len();

        let mut outer = self.sha.hasher(self.hash);
        outer.update(&self.opad[..self.block_len]);
        outer.update(&inner_digest[..inner_len]);
        outer.finish(out)
    }
}
