//! Bare-metal BLAKE3 Fiat-Shamir Challenger with 8-way NEON PoW grinding.
//!
//! Zero external dependencies, `#![no_std]` compatible, zero heap allocations.

use crate::blake3::{
    BLAKE3_IV, Blake3Xof, FLAG_CHUNK_END, FLAG_CHUNK_START, FLAG_DERIVE_KEY_MATERIAL, compress,
    pow_check8, pow_hash_u64_be, words_from_le_bytes_64,
};
use crate::field::F128;

/// Stateful BLAKE3-sponge Fiat-Shamir transcript challenger.
#[derive(Clone, Debug)]
pub struct FsChallenger {
    cv: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    block_counter: u64,
    squeeze_counter: u64,
}

impl FsChallenger {
    /// Initialize a new challenger with an explicit domain-separation label.
    pub fn new(domain_label: &[u8]) -> Self {
        let mut ch = Self {
            cv: BLAKE3_IV,
            buf: [0u8; 64],
            buf_len: 0,
            block_counter: 0,
            squeeze_counter: 0,
        };
        ch.observe_u64(domain_label.len() as u64);
        ch.observe_bytes(domain_label);
        ch
    }

    /// Compress the current buffer into `self.cv` (used on flush or full block).
    #[inline]
    fn compress_block(&mut self, len: usize, extra_flags: u32) {
        for b in &mut self.buf[len..] {
            *b = 0;
        }
        let words = words_from_le_bytes_64(&self.buf);
        let flags = if self.block_counter == 0 {
            FLAG_CHUNK_START | extra_flags
        } else {
            extra_flags
        };
        let st = compress(&self.cv, &words, self.block_counter, len as u32, flags);
        self.cv = [st[0], st[1], st[2], st[3], st[4], st[5], st[6], st[7]];
        self.block_counter += 1;
        self.buf_len = 0;
    }

    /// Absorb arbitrary bytes into the Fiat-Shamir transcript.
    #[inline]
    pub fn observe_bytes(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let space = 64 - self.buf_len;
            let take = space.min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                self.compress_block(64, 0);
            }
        }
    }

    #[inline]
    pub fn observe_u8(&mut self, v: u8) {
        self.observe_bytes(&[v]);
    }

    #[inline]
    pub fn observe_u64(&mut self, v: u64) {
        self.observe_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub fn observe_f128(&mut self, v: F128) {
        self.observe_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub fn observe_f128_slice(&mut self, values: &[F128]) {
        for &v in values {
            self.observe_f128(v);
        }
    }

    /// Snapshot the current transcript state into a finalized 32-byte chaining value
    /// (without discarding future absorption capability, and advancing `squeeze_counter`
    /// so consecutive squeezes without intermediate absorbs are domain-separated).
    fn ratchet_cv(&mut self) -> [u32; 8] {
        // Flush any buffered bytes and fold in a domain-separated ratchet block.
        let mut block = [0u32; 16];
        let mut tmp_buf = [0u8; 64];
        tmp_buf[..self.buf_len].copy_from_slice(&self.buf[..self.buf_len]);
        let words = words_from_le_bytes_64(&tmp_buf);
        let st = compress(
            &self.cv,
            &words,
            self.block_counter,
            self.buf_len as u32,
            FLAG_CHUNK_END,
        );
        self.cv = [st[0], st[1], st[2], st[3], st[4], st[5], st[6], st[7]];
        self.buf_len = 0;
        self.block_counter += 1;

        block[0] = self.squeeze_counter as u32;
        block[1] = (self.squeeze_counter >> 32) as u32;
        self.squeeze_counter += 1;
        let out = compress(
            &self.cv,
            &block,
            0,
            8,
            FLAG_CHUNK_START | FLAG_CHUNK_END | FLAG_DERIVE_KEY_MATERIAL,
        );
        [
            out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7],
        ]
    }

    /// Squeeze a fresh BLAKE3 XOF bound to all messages observed so far.
    #[inline]
    pub fn squeeze_xof(&mut self) -> Blake3Xof {
        let cv = self.ratchet_cv();
        Blake3Xof::from_cv(cv)
    }

    /// Sample one uniform `F128` challenge.
    #[inline]
    pub fn sample_f128(&mut self) -> F128 {
        self.squeeze_xof().next_f128()
    }

    /// Sample `n` uniform `F128` challenges into `out`.
    #[inline]
    pub fn sample_f128_into(&mut self, out: &mut [F128]) {
        let mut xof = self.squeeze_xof();
        for slot in out.iter_mut() {
            *slot = xof.next_f128();
        }
    }

    /// Sample `out.len()` i.i.d. uniform query indices in `[0, 2^log_domain)`.
    /// Zero rejection bias because `2^log_domain` divides `2^16` (all profiles have `log_domain <= 16`).
    #[inline]
    pub fn sample_queries(&mut self, log_domain: usize, out: &mut [usize]) {
        debug_assert!(log_domain > 0 && log_domain <= 16);
        let mask = (1u16 << log_domain) - 1;
        let mut xof = self.squeeze_xof();
        for slot in out.iter_mut() {
            *slot = (xof.next_u16() & mask) as usize;
        }
    }

    /// Sample `out.len()` uniform out-of-domain points in `GF(2^128) \ D`,
    /// where `D = { F128::new(x, 0) : x < 2^log_domain }`.
    pub fn sample_ood_points(&mut self, log_domain: usize, out: &mut [F128]) {
        let domain_bound = 1u64 << log_domain;
        let mut xof = self.squeeze_xof();
        for slot in out.iter_mut() {
            loop {
                let candidate = xof.next_f128();
                if candidate.hi != 0 || candidate.lo >= domain_bound {
                    *slot = candidate;
                    break;
                }
            }
        }
    }

    /// Prover-side PoW grinding: finds a `u64` nonce whose BLAKE3 PoW hash has at least `bits`
    /// leading zero bits, then absorbs the nonce into the transcript.
    /// Uses 8-way interleaved ARM64 NEON when available.
    pub fn grind_pow(&mut self, bits: u32) -> u64 {
        if bits == 0 {
            self.observe_u64(0);
            return 0;
        }
        debug_assert!(bits <= 32);
        let target = 1u64 << (64 - bits);
        let state_cv = self.ratchet_cv();

        let mut base = 0u64;
        let nonce = loop {
            if let Some(found) = pow_check8(&state_cv, base, target) {
                break found;
            }
            base = base.wrapping_add(8);
        };
        self.observe_u64(nonce);
        nonce
    }

    /// Verifier-side mirror of `grind_pow`: checks that `nonce` satisfies `bits` leading zeros
    /// against the current transcript state, and absorbs `nonce`.
    pub fn verify_pow(&mut self, nonce: u64, bits: u32) -> bool {
        if bits == 0 {
            self.observe_u64(nonce);
            return nonce == 0;
        }
        debug_assert!(bits <= 32);
        let target = 1u64 << (64 - bits);
        let state_cv = self.ratchet_cv();
        let ok = pow_hash_u64_be(&state_cv, nonce) < target;
        self.observe_u64(nonce);
        ok
    }
}
