//! Single-core bare-metal benchmark & proof-size breakdown for v2 circuit-based
//! stateless VEIL-Ligerito BLAKE3-preimage signatures.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use veil_ligerito::{
    KeyPair, N_ACTIVE_VARS, N_CONSTRAINTS, N_VARS, Profile, ProverScratch, S_EXPOSED,
    VerifierScratch, verify_with_scratch,
};

struct CountingAlloc;
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn reset_allocs() {
    ALLOC_COUNT.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
}

fn read_allocs() -> (usize, usize) {
    (
        ALLOC_COUNT.load(Ordering::Relaxed),
        ALLOC_BYTES.load(Ordering::Relaxed),
    )
}

fn bench_profile(profile: Profile, iters: usize) {
    let p = profile.params();
    println!("==================================================================");
    println!(
        "Profile: {}  (BLAKE3 R1CS: {} active vars / {} padded, {} constraints)",
        profile.name(),
        N_ACTIVE_VARS,
        N_VARS,
        N_CONSTRAINTS
    );
    println!(
        "  N = {}, k_pad = {}, q = {}, fold_pow = {}b, query_pow = {}b, s_exposed = {}",
        p.domain_size(),
        p.k_pad,
        p.num_queries,
        p.fold_pow_bits,
        p.query_pow_bits,
        S_EXPOSED
    );
    println!("------------------------------------------------------------------");

    let t0 = Instant::now();
    let kp = KeyPair::generate(profile, &[0x42u8; 32]);
    let kg_us = t0.elapsed().as_secs_f64() * 1e6;

    let mut p_scratch = ProverScratch::new(profile);
    let mut v_scratch = VerifierScratch::new(profile);
    let msg = b"stateless unbounded unconditionally-zk blake3 preimage signature";

    // Warmup.
    let warm_sig = kp.sign_with_scratch(msg, &[0x01u8; 32], &mut p_scratch);
    assert!(verify_with_scratch(&kp.pk, msg, &warm_sig, &mut v_scratch));

    let mut sign_ms_vec = Vec::with_capacity(iters);
    let mut ver_ms_vec = Vec::with_capacity(iters);
    let mut last_sig = warm_sig;

    let mut total_sign_allocs = 0usize;
    let mut total_ver_allocs = 0usize;

    for i in 0..iters {
        let seed = [(i as u8).wrapping_add(0x10); 32];
        reset_allocs();
        let ts = Instant::now();
        let sig = kp.sign_with_scratch(msg, &seed, &mut p_scratch);
        let sign_ms = ts.elapsed().as_secs_f64() * 1e3;
        let (sa, _) = read_allocs();
        total_sign_allocs += sa;
        sign_ms_vec.push(sign_ms);

        reset_allocs();
        let tv = Instant::now();
        let ok = verify_with_scratch(&kp.pk, msg, &sig, &mut v_scratch);
        let ver_ms = tv.elapsed().as_secs_f64() * 1e3;
        let (va, _) = read_allocs();
        total_ver_allocs += va;
        assert!(ok, "verification failed on iter {i}");
        ver_ms_vec.push(ver_ms);
        last_sig = sig;
    }

    sign_ms_vec.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ver_ms_vec.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med_sign = sign_ms_vec[iters / 2];
    let med_ver = ver_ms_vec[iters / 2];
    let sb = last_sig.size_breakdown();

    println!("  KeyGen (BLAKE3(sk)): {:8.2} us   (pk = 33 bytes)", kg_us);
    println!(
        "  Sign   (median/{iters}):  {:8.2} ms   (avg allocs/sign: {:.1})",
        med_sign,
        total_sign_allocs as f64 / iters as f64
    );
    println!(
        "  Verify (median/{iters}):  {:8.2} ms   (avg allocs/ver:  {:.1})",
        med_ver,
        total_ver_allocs as f64 / iters as f64
    );
    println!(
        "  Proof size:          {:8} bytes ({:.2} KiB)",
        sb.total_bytes,
        sb.total_bytes as f64 / 1024.0
    );
    println!(
        "    - Header + masked PIOP: {:6} B",
        sb.header_and_piop_bytes
    );
    println!(
        "    - Witness PCS fold:     {:6} B",
        sb.witness_pcs_fold_bytes
    );
    println!(
        "    - VEIL ZkR1CSEval fold: {:6} B",
        sb.veil_r1cs_fold_bytes
    );
    println!(
        "    - Opened leaves ({:3}):  {:6} B  (20 lanes; 4 reconstructed)",
        sb.unique_queries, sb.opened_leaves_bytes
    );
    println!(
        "    - Merkle siblings ({:3}):{:6} B",
        sb.merkle_hashes, sb.merkle_siblings_bytes
    );
    println!();
}

fn main() {
    bench_profile(Profile::SecureUdr128, 25);
    bench_profile(Profile::CompactUdr128, 15);
}
