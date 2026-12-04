//! Single-core latency, allocation, proof-size, and cycle/tick benchmark for `veil-ligerito`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use veil_ligerito::{KeyPair, Profile, ProverScratch, VerifierScratch, verify_with_scratch};

struct CountingAlloc;

static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn reset_alloc() {
    ALLOC_COUNT.store(0, Relaxed);
    ALLOC_BYTES.store(0, Relaxed);
}

fn read_alloc() -> (usize, usize) {
    (ALLOC_COUNT.load(Relaxed), ALLOC_BYTES.load(Relaxed))
}

fn main() {
    println!("=== VEIL-ZK Bare-Metal Ligerito Prefix-Reveal Single-Core Benchmark ===");
    println!(
        "arch = {}, target_aes = {}, target_neon = {}",
        std::env::consts::ARCH,
        cfg!(all(target_arch = "aarch64", target_feature = "aes")),
        cfg!(all(target_arch = "aarch64", target_feature = "neon")),
    );
    println!();
    println!(
        "{:<13} {:>7} {:>9} {:>9} {:>9} {:>10} {:>10} {:>11}",
        "Profile", "Proof B", "KeyGen", "Sign", "Verify", "Sign allocs", "Ver allocs", "MaxUses"
    );
    println!("{}", "-".repeat(86));

    let msg = b"VEIL-Ligerito single-core mobile benchmark message";
    let iters = 25usize;

    for profile in Profile::ALL {
        let ntt = profile.build_ntt();
        let mut ps = ProverScratch::new(profile);
        let mut vs = VerifierScratch::new(profile);

        // Warm-up.
        let kp = KeyPair::generate(profile, &ntt, [0x01u8; 32]);
        let sig = kp.sign_with_scratch(&ntt, msg, [0x02u8; 32], &mut ps);
        assert!(verify_with_scratch(&kp.pk, &ntt, msg, &sig, &mut vs));

        // KeyGen timing.
        let mut best_kg = u128::MAX;
        for i in 0..iters {
            let mut seed = [0u8; 32];
            seed[0] = i as u8;
            let t0 = Instant::now();
            let _kp = KeyPair::generate(profile, &ntt, seed);
            best_kg = best_kg.min(t0.elapsed().as_nanos());
        }

        // Sign timing + allocation measurement.
        let mut best_sign = u128::MAX;
        let mut last_sig = sig;
        let mut sign_allocs = (0, 0);
        for i in 0..iters {
            let mut seed = [0u8; 32];
            seed[0] = (i + 10) as u8;
            reset_alloc();
            let t0 = Instant::now();
            last_sig = kp.sign_with_scratch(&ntt, msg, seed, &mut ps);
            let dt = t0.elapsed().as_nanos();
            if i == 0 {
                sign_allocs = read_alloc();
            }
            best_sign = best_sign.min(dt);
        }

        // Verify timing + allocation measurement (should be 0 allocs!).
        let mut best_ver = u128::MAX;
        let mut ver_allocs = (0, 0);
        for i in 0..iters {
            reset_alloc();
            let t0 = Instant::now();
            let ok = verify_with_scratch(&kp.pk, &ntt, msg, &last_sig, &mut vs);
            let dt = t0.elapsed().as_nanos();
            assert!(ok);
            if i == 0 {
                ver_allocs = read_alloc();
            }
            best_ver = best_ver.min(dt);
        }

        let bd = last_sig.size_breakdown();
        println!(
            "{:<13} {:>7} {:>7.3}ms {:>7.3}ms {:>7.3}ms {:>4} ({:>5}B) {:>4} ({:>4}B) {:>8}",
            profile.name(),
            bd.total_bytes,
            best_kg as f64 / 1e6,
            best_sign as f64 / 1e6,
            best_ver as f64 / 1e6,
            sign_allocs.0,
            sign_allocs.1,
            ver_allocs.0,
            ver_allocs.1,
            profile.params().max_uses,
        );
    }

    println!();
    println!("Detailed proof-size breakdown (bytes):");
    for profile in Profile::ALL {
        let ntt = profile.build_ntt();
        let kp = KeyPair::generate(profile, &ntt, [0x01u8; 32]);
        let sig = kp.sign(&ntt, msg, [0x02u8; 32]);
        let bd = sig.size_breakdown();
        println!(
            "  {:<13}: total={:>5} B (hdr={}, ood={}, delta={}, x={}, leaves={}, pk_mk={}, sig_mk={})",
            profile.name(),
            bd.total_bytes,
            bd.header_bytes,
            bd.ood_bytes,
            bd.delta_tail_bytes,
            bd.x_comb_bytes,
            bd.pk_leaves_bytes,
            bd.pk_merkle_bytes,
            bd.sig_merkle_bytes
        );
    }
}
