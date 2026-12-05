//! Bare-metal Stateless Unconditionally-ZK BLAKE3-Preimage Signature Scheme.
//!
//! `#![no_std]` + `alloc`, zero external dependencies. Built on Flock's GF(2^128) GHASH
//! arithmetic, LCH Additive NTT, and 8-way NEON BLAKE3 Merkle commitments, proving a
//! 14,592-constraint carry-free BLAKE3 compression R1CS circuit with full unconditional
//! zero-knowledge via VEIL (Dalal-Hemo-Rabinovich-Rothblum, ePrint 2026/683).

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod blake3;
pub mod blake3_r1cs;
pub mod field;
pub mod merkle;
pub mod ntt;
pub mod protocol;
pub mod sumcheck;
pub mod transcript;
pub mod veil_zk;

pub use blake3::{Blake3Xof, Hash};
pub use blake3_r1cs::{LOG_VARS, N_ACTIVE_VARS, N_CONSTRAINTS, N_VARS, blake3_hash_64};
pub use field::F128;
pub use ntt::AdditiveNtt;
pub use protocol::{
    DOMAIN_LABEL, KeyPair, Params, Profile, ProverScratch, PublicKey, S_EXPOSED, Signature,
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

            assert_eq!(a * b, a.mul_portable(b));
            assert_eq!(a * b, b * a);
            assert_eq!((a * b) * c, a * (b * c));
            assert_eq!(a * (b + c), a * b + a * c);
            assert_eq!(a + a, F128::ZERO);
            assert_eq!(a * F128::ONE, a);
            assert_eq!(a * F128::ZERO, F128::ZERO);
        }

        for _ in 0..20 {
            let a = xof.next_f128();
            if !a.is_zero() {
                assert_eq!(a * a.inv(), F128::ONE);
            }
        }
    }

    #[test]
    fn blake3_neon8_matches_scalar_including_24lane_leaves() {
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

        // Verify 8-way NEON 24-lane leaf hashing matches scalar bit-for-bit.
        let mut blocks6 = [[[0u32; 16]; 8]; 6];
        for b in 0..6 {
            for j in 0..8 {
                for w in 0..16 {
                    blocks6[b][j][w] = xof.next_u64() as u32;
                }
            }
        }
        let mut leaves_out = [[0u8; 32]; 8];
        blake3::hash_24lane_leaves8(&blocks6, &counters, &mut leaves_out);
        for j in 0..8 {
            let mut single = [[0u32; 16]; 6];
            for b in 0..6 {
                single[b] = blocks6[b][j];
            }
            assert_eq!(leaves_out[j], blake3::hash_24lane_leaf(counters[j], &single));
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
    fn ntt_inverse_and_hadamard_code_identities() {
        let log_n = 13;
        let n = 1usize << log_n;
        let ntt = AdditiveNtt::standard(log_n);
        let had = veil_zk::HadamardCode::new(log_n);
        let mut xof = Blake3Xof::from_seed(&[0xABu8; 32], 3);

        // Verify forward/inverse roundtrip on 512-point NTT.
        let mut orig = [F128::ZERO; 512];
        for slot in orig.iter_mut() {
            *slot = xof.next_f128();
        }
        let mut work = orig;
        had.ntt_512.forward_from_layer(&mut work, 0);
        had.ntt_512.inverse(&mut work);
        assert_eq!(work, orig);

        // Verify arbitrary-length RS encode matches eval_lch_poly everywhere.
        let msg: Vec<F128> = (0..1168).map(|_| xof.next_f128()).collect();
        let mut cw = vec![F128::ZERO; n];
        ntt.rs_encode_arbitrary(&msg, &mut cw);
        for j in [0, 1, 7, 511, 4095, 8191] {
            assert_eq!(ntt.eval_lch_poly(&msg, F128::new(j as u64, 0)), cw[j]);
        }

        // Verify multiplicative k-ZK code C_had and product code C★ reduction D.
        let k_pad = 144;
        let k_star = 2 * (4 + k_pad) - 1;
        let a = [xof.next_f128(), xof.next_f128(), xof.next_f128(), xof.next_f128()];
        let b = [xof.next_f128(), xof.next_f128(), xof.next_f128(), xof.next_f128()];
        let c = [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]];
        let pa: Vec<F128> = (0..k_pad).map(|_| xof.next_f128()).collect();
        let pb: Vec<F128> = (0..k_pad).map(|_| xof.next_f128()).collect();
        let pc: Vec<F128> = (0..k_pad).map(|_| xof.next_f128()).collect();

        let mut ca = vec![F128::ZERO; n];
        let mut cb = vec![F128::ZERO; n];
        let mut cc = vec![F128::ZERO; n];
        had.encode_had(&ntt, &a, &pa, &mut ca);
        had.encode_had(&ntt, &b, &pb, &mut cb);
        had.encode_had(&ntt, &c, &pc, &mut cc);

        for j in [0, 13, 512, 7777] {
            assert_eq!(had.eval_had_at(&ntt, &a, &pa, j), ca[j]);
        }

        let mut h_coeffs = vec![F128::ZERO; k_star];
        had.hadamard_residual_coeffs(&ca, &cb, &cc, k_star, &mut h_coeffs);
        // Because a ∘ b == c, D(h_coeffs) MUST be [0, 0, 0, 0]!
        assert_eq!(had.reduce_star(&ntt, &h_coeffs), [F128::ZERO; 4]);
        // And C★(h_coeffs) MUST match ca ∘ cb + cc on ALL 8,192 points!
        let mut c_star = vec![F128::ZERO; n];
        ntt.rs_encode_arbitrary(&h_coeffs, &mut c_star);
        for j in 0..n {
            assert_eq!(c_star[j], ca[j] * cb[j] + cc[j]);
        }

        // Flip c[2] by 1 -> D(h_coeffs) MUST equal [0, 0, 1, 0]!
        let mut c_bad = c;
        c_bad[2] += F128::ONE;
        had.encode_had(&ntt, &c_bad, &pc, &mut cc);
        had.hadamard_residual_coeffs(&ca, &cb, &cc, k_star, &mut h_coeffs);
        assert_eq!(
            had.reduce_star(&ntt, &h_coeffs),
            [F128::ZERO, F128::ZERO, F128::ONE, F128::ZERO]
        );
    }

    #[test]
    fn blake3_r1cs_completeness_and_soundness_sanity() {
        let mut xof = Blake3Xof::from_seed(&[0x33u8; 32], 4);
        let mut z_bits = vec![0u8; N_VARS];

        for trial in 0..5 {
            let mut sk = [0u8; 64];
            xof.fill_bytes(&mut sk);
            let pk_direct = blake3_hash_64(&sk);
            let pk_witness = blake3_r1cs::generate_witness_bits(&sk, &mut z_bits);
            assert_eq!(pk_direct, pk_witness, "trial {trial} digest mismatch");
            assert!(blake3_r1cs::check_witness_satisfies_r1cs(&z_bits, &pk_direct));

            // Flipping any bit in sk, pk, or internal G witness MUST break R1CS!
            for flip_idx in [
                0,
                1,
                100,
                blake3_r1cs::SK_BASE,
                blake3_r1cs::SK_BASE + 255,
                blake3_r1cs::G_WITNESS_BASE + 17,
                blake3_r1cs::G_WITNESS_BASE + 5000,
                blake3_r1cs::N_ACTIVE_VARS - 1,
            ] {
                z_bits[flip_idx] ^= 1;
                assert!(
                    !blake3_r1cs::check_witness_satisfies_r1cs(&z_bits, &pk_direct),
                    "flip at wire {flip_idx} was not caught by R1CS!"
                );
                z_bits[flip_idx] ^= 1;
            }
        }
    }

    #[test]
    fn stateless_unbounded_sign_verify_and_tamper_resistance() {
        for profile in [Profile::SecureUdr128, Profile::CompactUdr128] {
            let kp = KeyPair::generate(profile, &[0x11u8; 32]);
            let mut p_scratch = ProverScratch::new(profile);
            let mut v_scratch = VerifierScratch::new(profile);

            // Sign 5 distinct messages with the SAME 32-byte pk (unbounded stateless!).
            for i in 0u8..5 {
                let msg = [b'm', b's', b'g', b'-', b'0' + i];
                let seed = [i.wrapping_add(0xA0); 32];
                let sig = kp.sign_with_scratch(&msg, &seed, &mut p_scratch);

                assert!(verify_with_scratch(&kp.pk, &msg, &sig, &mut v_scratch));

                // Wire serialization roundtrip.
                let bytes = sig.to_bytes();
                let decoded = Signature::from_bytes(&bytes).expect("decode failed");
                assert_eq!(decoded, sig);
                assert!(verify_with_scratch(&kp.pk, &msg, &decoded, &mut v_scratch));

                // Wrong message MUST fail.
                assert!(!verify_with_scratch(&kp.pk, b"wrong msg", &sig, &mut v_scratch));
            }

            // Exhaustive tamper checks on a single signature.
            let msg = b"stateless veil blake3 circuit signature";
            let sig = kp.sign_with_scratch(msg, &[0x55u8; 32], &mut p_scratch);
            assert!(verify_with_scratch(&kp.pk, msg, &sig, &mut v_scratch));

            // 1. Wrong public key (flip 1 bit of BLAKE3 digest).
            let mut bad_pk = kp.pk;
            bad_pk.digest[0] ^= 1;
            assert!(!verify_with_scratch(&bad_pk, msg, &sig, &mut v_scratch));

            // 2. Tamper masked PIOP vector v_masked.
            let mut bad = sig.clone();
            bad.v_masked[protocol::VA_IDX] += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            // 3. Tamper witness PCS folded row g_data.
            let mut bad = sig.clone();
            bad.g_data[0] += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            // 4. Tamper VEIL ZkR1CSEval alpha_a / beta_dot / gamma_had / phi / x_dot / x_had.
            let mut bad = sig.clone();
            bad.alpha_a += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.beta_dot += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.gamma_had += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.phi[0] += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.x_dot_data[0] += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.x_had_data[0] += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            // 5. Tamper opened leaf lane & Merkle sibling & PoW nonces.
            let mut bad = sig.clone();
            bad.opened_cols[0][0] += F128::ONE;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.siblings[0][0] ^= 1;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.fold_pow_nonce ^= 1;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));

            let mut bad = sig.clone();
            bad.query_pow_nonce ^= 1;
            assert!(!verify_with_scratch(&kp.pk, msg, &bad, &mut v_scratch));
        }
    }
}
