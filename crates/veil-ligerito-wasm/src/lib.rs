//! Minimal zero-dependency WebAssembly bindings for `veil-ligerito`.
//!
//! Designed to be embedded directly as a base64 WASM blob inside a single standalone HTML file.

use std::cell::RefCell;
use std::slice;

use veil_ligerito::{
    AdditiveNtt, KeyPair, Profile, ProverScratch, PublicKey, Signature, VerifierScratch,
    verify_with_scratch,
};

struct WasmState {
    ntts: [Option<AdditiveNtt>; 4],
    prover_scratches: [Option<ProverScratch>; 4],
    verifier_scratches: [Option<VerifierScratch>; 4],
    active_kp: Option<KeyPair>,
}

impl WasmState {
    const fn new() -> Self {
        Self {
            ntts: [None, None, None, None],
            prover_scratches: [None, None, None, None],
            verifier_scratches: [None, None, None, None],
            active_kp: None,
        }
    }

    fn ensure_profile(&mut self, profile: Profile) {
        let idx = profile as usize;
        if self.ntts[idx].is_none() {
            self.ntts[idx] = Some(profile.build_ntt());
            self.prover_scratches[idx] = Some(ProverScratch::new(profile));
            self.verifier_scratches[idx] = Some(VerifierScratch::new(profile));
        }
    }
}

// Single-threaded WASM global state.
struct SyncCell(RefCell<WasmState>);
unsafe impl Sync for SyncCell {}

static STATE: SyncCell = SyncCell(RefCell::new(WasmState::new()));

#[unsafe(no_mangle)]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len);
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, 0, len);
        }
    }
}

/// Pre-initialize NTT tables and scratch buffers for `profile_id` (0..=3).
#[unsafe(no_mangle)]
pub extern "C" fn wasm_init_profile(profile_id: u8) -> i32 {
    let Some(profile) = Profile::from_id(profile_id) else {
        return -1;
    };
    STATE.0.borrow_mut().ensure_profile(profile);
    0
}

/// Generate a keypair from a 32-byte `secret_prefix` and 32-byte `pad_seed`.
/// Writes the 33-byte serialized `PublicKey` into `pk_out_ptr`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_keygen(
    profile_id: u8,
    secret_ptr: *const u8,
    pad_seed_ptr: *const u8,
    pk_out_ptr: *mut u8,
) -> i32 {
    let Some(profile) = Profile::from_id(profile_id) else {
        return -1;
    };
    let secret: [u8; 32] = unsafe { slice::from_raw_parts(secret_ptr, 32) }
        .try_into()
        .unwrap();
    let pad_seed: [u8; 32] = unsafe { slice::from_raw_parts(pad_seed_ptr, 32) }
        .try_into()
        .unwrap();

    let mut st = STATE.0.borrow_mut();
    st.ensure_profile(profile);
    let ntt = st.ntts[profile as usize].as_ref().unwrap();
    let kp = KeyPair::from_secret_prefix(profile, ntt, secret, pad_seed);
    let pk_bytes = kp.pk.to_bytes();
    unsafe {
        slice::from_raw_parts_mut(pk_out_ptr, 33).copy_from_slice(&pk_bytes);
    }
    st.active_kp = Some(kp);
    0
}

/// Sign `msg` using the active keypair and a fresh 32-byte `sign_seed`.
/// Returns a newly allocated buffer containing the serialized `Signature` and writes its length
/// to `*out_len_ptr`. Caller frees it with `wasm_dealloc(ptr, len)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_sign(
    msg_ptr: *const u8,
    msg_len: usize,
    sign_seed_ptr: *const u8,
    out_len_ptr: *mut u32,
) -> *mut u8 {
    let msg = unsafe { slice::from_raw_parts(msg_ptr, msg_len) };
    let sign_seed: [u8; 32] = unsafe { slice::from_raw_parts(sign_seed_ptr, 32) }
        .try_into()
        .unwrap();

    let mut st = STATE.0.borrow_mut();
    let Some(kp) = st.active_kp.as_ref() else {
        unsafe { *out_len_ptr = 0 };
        return core::ptr::null_mut();
    };
    let idx = kp.profile as usize;
    let kp_ptr: *const KeyPair = kp;
    let ntt_ptr: *const AdditiveNtt = st.ntts[idx].as_ref().unwrap();
    let ps = st.prover_scratches[idx].as_mut().unwrap();

    // SAFETY: `kp` and `ntt` are disjoint fields of `WasmState` from `prover_scratches`.
    let sig = unsafe { (*kp_ptr).sign_with_scratch(&*ntt_ptr, msg, sign_seed, ps) };
    let bytes = sig.to_bytes().into_boxed_slice();
    let len = bytes.len();
    let ptr = Box::into_raw(bytes) as *mut u8;
    unsafe { *out_len_ptr = len as u32 };
    ptr
}

/// Verify a serialized `Signature` against a 33-byte serialized `PublicKey` and `msg`.
/// Returns `1` if valid, `0` if invalid, `-1` if malformed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_verify(
    pk_ptr: *const u8,
    msg_ptr: *const u8,
    msg_len: usize,
    sig_ptr: *const u8,
    sig_len: usize,
) -> i32 {
    let pk_bytes = unsafe { slice::from_raw_parts(pk_ptr, 33) };
    let Some(pk) = PublicKey::from_bytes(pk_bytes) else {
        return -1;
    };
    let msg = unsafe { slice::from_raw_parts(msg_ptr, msg_len) };
    let sig_bytes = unsafe { slice::from_raw_parts(sig_ptr, sig_len) };
    let Some(sig) = Signature::from_bytes(sig_bytes) else {
        return -1;
    };

    let mut st = STATE.0.borrow_mut();
    st.ensure_profile(pk.profile);
    let idx = pk.profile as usize;
    let ntt_ptr: *const AdditiveNtt = st.ntts[idx].as_ref().unwrap();
    let vs = st.verifier_scratches[idx].as_mut().unwrap();

    // SAFETY: `ntts` and `verifier_scratches` are disjoint fields of `WasmState`.
    let ok = unsafe { verify_with_scratch(&pk, &*ntt_ptr, msg, &sig, vs) };
    if ok { 1 } else { 0 }
}

/// Write 8 `u32` breakdown fields into `out_u32x8`:
/// `[total, header, ood, delta_tail, x_comb, pk_leaves, pk_merkle, sig_merkle]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_sig_breakdown(
    sig_ptr: *const u8,
    sig_len: usize,
    out_u32x8: *mut u32,
) -> i32 {
    let sig_bytes = unsafe { slice::from_raw_parts(sig_ptr, sig_len) };
    let Some(sig) = Signature::from_bytes(sig_bytes) else {
        return -1;
    };
    let bd = sig.size_breakdown();
    let out = unsafe { slice::from_raw_parts_mut(out_u32x8, 8) };
    out[0] = bd.total_bytes as u32;
    out[1] = bd.header_bytes as u32;
    out[2] = bd.ood_bytes as u32;
    out[3] = bd.delta_tail_bytes as u32;
    out[4] = bd.x_comb_bytes as u32;
    out[5] = bd.pk_leaves_bytes as u32;
    out[6] = bd.pk_merkle_bytes as u32;
    out[7] = bd.sig_merkle_bytes as u32;
    0
}
