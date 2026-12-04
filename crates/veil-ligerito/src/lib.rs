//! Bare-metal VEIL-ZK Ligerito Prefix-Reveal Signature Scheme.
//!
//! `#![no_std]` + `alloc`, zero external dependencies. Built on Flock's GF(2^128) GHASH
//! arithmetic, LCH Additive NTT, and 8-way NEON BLAKE3 Merkle commitments, made perfectly
//! zero-knowledge via VEIL (Dalal-Hemo-Rabinovich-Rothblum, ePrint 2026/683).

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod blake3;
pub mod field;
pub mod merkle;
pub mod ntt;
pub mod protocol;
pub mod transcript;

pub use blake3::{Blake3Xof, Hash};
pub use field::F128;
pub use ntt::AdditiveNtt;
pub use protocol::{
    DOMAIN_LABEL, KeyPair, PREFIX_LEN, Params, Profile, ProverScratch, PublicKey, Signature,
    SizeBreakdown, VerifierScratch, verify, verify_with_scratch,
};

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn field_laws_and_simd_matches_portable() {
        let mut xof = Blake3Xof::from_seed(&[0x42u8; 32], 1);
        for _ in 0..500 {
            let a = xof.next_f128();
            let b = xof.next_f128();
            let c = xof.next_f128();

            // SIMD / hardware mul matches portable bit-for-bit.
            assert_eq!(a * b, a.mul_portable(b));
            assert_eq!(a * b, b * a);
            assert_eq!((a * b) * c, a * (b * c));
            assert_eq!(a * (b + c), a * b + a * c);
            assert_eq!(a + a, F128::ZERO);
            assert_eq!(a * F128::ONE, a);
            assert_eq!(a * F128::ZERO, F128::ZERO);
        }

        // Inversion check on non-zero elements.
        for _ in 0..20 {
            let a = xof.next_f128();
            if !a.is_zero() {
                assert_eq!(a * a.inv(), F128::ONE);
            }
        }
    }

    #[test]
    fn blake3_neon8_matches_scalar() {
        let mut xof = Blake3Xof::from_seed(&[0x77u8; 32], 2);
        let mut cv = [0u32; 8];
        for w in cv.iter_mut() {
            *w = xof.next_u64() as u32;
        }
        let mut blocks = [[0u32; 16]; 8];
        let mut counters = [0u64; 8];
        for lane in 0..8 {
            counters[lane] = xof.next_u64();
            for w in 0..16 {
                blocks[lane][w] = xof.next_u64() as u32;
            }
        }
        let mut batch_out = [[0u8; 32]; 8];
        blake3::compress8_cv(
            &cv,
            &blocks,
            &counters,
            32,
            blake3::FLAG_CHUNK_START | blake3::FLAG_CHUNK_END,
            &mut batch_out,
        );
        for lane in 0..8 {
            let st = blake3::compress(
                &cv,
                &blocks[lane],
                counters[lane],
                32,
                blake3::FLAG_CHUNK_START | blake3::FLAG_CHUNK_END,
            );
            let scalar = blake3::le_bytes_from_words_8(&[
                st[0], st[1], st[2], st[3], st[4], st[5], st[6], st[7],
            ]);
            assert_eq!(batch_out[lane], scalar);
        }

        // PoW 8-way check matches scalar.
        let target = 1u64 << (64 - 10);
        let mut base = 0u64;
        for _ in 0..2000 {
            let neon_res = blake3::pow_check8(&cv, base, target);
            let mut scalar_res = None;
            for j in 0..8u64 {
                let n = base + j;
                if blake3::pow_hash_u64_be(&cv, n) < target {
                    scalar_res = Some(n);
                    break;
                }
            }
            assert_eq!(neon_res, scalar_res);
            base += 8;
        }
    }

    #[test]
    fn ntt_linearity_and_lch_eval_matches_codeword() {
        let log_n = 10;
        let k = 64;
        let n = 1usize << log_n;
        let ntt = AdditiveNtt::standard(log_n);
        let mut xof = Blake3Xof::from_seed(&[0xABu8; 32], 3);

        let a: Vec<F128> = (0..k).map(|_| xof.next_f128()).collect();
        let b: Vec<F128> = (0..k).map(|_| xof.next_f128()).collect();
        let rho = xof.next_f128();
        let comb: Vec<F128> = (0..k).map(|i| rho * a[i] + b[i]).collect();

        let mut ca = vec![F128::ZERO; n];
        let mut cb = vec![F128::ZERO; n];
        let mut cc = vec![F128::ZERO; n];
        ntt.rs_encode(&a, &mut ca);
        ntt.rs_encode(&b, &mut cb);
        ntt.rs_encode(&comb, &mut cc);

        // Linearity: C(rho * a + b) == rho * C(a) + C(b) everywhere.
        for i in 0..n {
            assert_eq!(cc[i], rho * ca[i] + cb[i]);
        }

        // Direct LCH polynomial evaluation at every domain point x ∈ D matches rs_encode[x]!
        for x in 0..n {
            let z = F128::new(x as u64, 0);
            assert_eq!(ntt.eval_lch_poly(&a, z), ca[x], "mismatch at domain point {x}");
        }

        // Linearity at OOD points outside D.
        let alpha = F128::new(0x1234_5678_9ABC_DEF0, 0xFEDC_BA98_7654_3210);
        assert_eq!(
            ntt.eval_lch_poly(&comb, alpha),
            rho * ntt.eval_lch_poly(&a, alpha) + ntt.eval_lch_poly(&b, alpha)
        );
    }

    #[test]
    fn all_profiles_roundtrip_wire_and_tamper_resistance() {
        let msg = b"hello veil-ligerito post-quantum signature";
        for profile in Profile::ALL {
            let ntt = profile.build_ntt();
            let kp = KeyPair::generate(profile, &ntt, [0x11u8; 32]);
            let mut ps = ProverScratch::new(profile);
            let mut vs = VerifierScratch::new(profile);

            let sig = kp.sign_with_scratch(&ntt, msg, [0x22u8; 32], &mut ps);
            assert!(
                verify_with_scratch(&kp.pk, &ntt, msg, &sig, &mut vs),
                "honest signature failed for {}",
                profile.name()
            );

            // Wire format roundtrip.
            let wire = sig.to_bytes();
            let decoded = Signature::from_bytes(&wire).expect("wire decode failed");
            assert_eq!(sig, decoded);
            assert!(verify_with_scratch(&kp.pk, &ntt, msg, &decoded, &mut vs));

            // PublicKey wire roundtrip.
            let pk_bytes = kp.pk.to_bytes();
            assert_eq!(PublicKey::from_bytes(&pk_bytes), Some(kp.pk));

            // Tamper 1: wrong message must fail.
            assert!(!verify_with_scratch(
                &kp.pk,
                &ntt,
                b"tampered message",
                &sig,
                &mut vs
            ));

            // Tamper 2: wrong public key (different secret prefix) must fail.
            let kp2 = KeyPair::generate(profile, &ntt, [0x99u8; 32]);
            assert!(!verify_with_scratch(&kp2.pk, &ntt, msg, &sig, &mut vs));

            // Tamper 3: flip a bit in delta_tail.
            let mut bad = sig.clone();
            bad.delta_tail[0].lo ^= 1;
            assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));

            // Tamper 4: flip a bit in x_comb.
            let mut bad = sig.clone();
            bad.x_comb[0].lo ^= 1;
            assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));

            // Tamper 5: flip a bit in opened pk_leaf.
            let mut bad = sig.clone();
            bad.pk_leaves[0].lo ^= 1;
            assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));

            // Tamper 6: flip a bit in pk_siblings / sig_siblings.
            let mut bad = sig.clone();
            bad.pk_siblings[0][0] ^= 1;
            assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));
            let mut bad = sig.clone();
            bad.sig_siblings[0][0] ^= 1;
            assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));

            // Tamper 7: flip a PoW nonce (when PoW > 0).
            if profile.params().fold_pow_bits > 0 {
                let mut bad = sig.clone();
                bad.fold_pow_nonce ^= 1;
                assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));
            }
            if profile.params().query_pow_bits > 0 {
                let mut bad = sig.clone();
                bad.query_pow_nonce ^= 1;
                assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));
            }

            // Tamper 8: sig_root == pk.root replay rejected.
            let mut bad = sig.clone();
            bad.sig_root = kp.pk.root;
            assert!(!verify_with_scratch(&kp.pk, &ntt, msg, &bad, &mut vs));
        }
    }

    #[test]
    fn explicit_prefix_reuse_across_four_signatures_multi4() {
        let profile = Profile::Multi4Udr128;
        let ntt = profile.build_ntt();
        let secret = *b"0123456789abcdef0123456789abcdef";
        let kp = KeyPair::from_secret_prefix(profile, &ntt, secret, [0x55u8; 32]);
        assert_eq!(kp.secret_prefix_bytes(), secret);

        let mut ps = ProverScratch::new(profile);
        let mut vs = VerifierScratch::new(profile);
        for i in 0u8..4 {
            let msg = [b'm', b's', b'g', b'_', b'0' + i];
            let sig = kp.sign_with_scratch(&ntt, &msg, [0xA0 + i; 32], &mut ps);
            assert!(verify_with_scratch(&kp.pk, &ntt, &msg, &sig, &mut vs));
        }
    }

    #[test]
    fn cross_check_lean_vectors() {
        // 1. Concrete F128 GHASH mul & inv vectors (verified bit-for-bit in Lean CrossCheck.lean).
        let a = F128::new(0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210);
        let b = F128::new(0xdead_beef_cafe_babe, 0x1337_c0de_4242_9999);
        let prod = a * b;
        let inv_a = a.inv();
        assert_eq!(a * inv_a, F128::ONE);

        // 2. Concrete LCH AdditiveNtt::rs_encode vector for K = 4, N = 8 (log_k = 2, log_n = 3).
        let ntt = AdditiveNtt::standard(3);
        let msg = [
            F128::new(0x1111_2222_3333_4444, 0x5555_6666_7777_8888),
            F128::new(0x9999_aaaa_bbbb_cccc, 0xdddd_eeee_ffff_0001),
            F128::new(0x0102_0304_0506_0708, 0x090a_0b0c_0d0e_0f10),
            F128::new(0xface_b00c_1234_5678, 0x8765_4321_c001_d00d),
        ];
        let mut cw = [F128::ZERO; 8];
        ntt.rs_encode(&msg, &mut cw);

        // Pinned constants cross-checked bit-for-bit by Lean `CrossCheck.lean` (`decide`, 0 axioms).
        assert_eq!(prod, F128::new(0x0278463cb20b1014, 0xbdb3e4a142477e49));
        assert_eq!(prod, a.mul_portable(b));
        assert_eq!(inv_a, F128::new(0x378dae2c9158051f, 0xa1e686646988f5d3));
        let expected_cw = [
            F128::new(0x1111222233334444, 0x5555666677778888),
            F128::new(0x8888888888888888, 0x8888888888888889),
            F128::new(0xd6bd146b652a7624, 0xe92e36f405842780),
            F128::new(0xb5ea0ecdcca5ec90, 0xb3969b3b3a7af78c),
            F128::new(0x0be50231712fb6a9, 0x5960cce7a6bc2a5e),
            F128::new(0x8cdb08b3a62d8efc, 0x97e2a8cdd947ca73),
            F128::new(0x1a3cb418b6943515, 0xde31857bd4410539),
            F128::new(0x67cc0e9673a25b38, 0x97d6a2706bbb3519),
        ];
        assert_eq!(cw, expected_cw);
    }
}
