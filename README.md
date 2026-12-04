# VEIL-Ligerito: Bare-Metal Zero-Knowledge Prefix-Reveal Signatures

A zero-dependency, `#![no_std]`-compatible Rust implementation, self-contained single-file HTML/WASM workbench, and machine-checked **Lean 4** formal proof of a **VEIL-ZK Ligerito prefix-reveal signature scheme** built directly on bare-metal primitives from [Succinct Labs' Flock](https://github.com/succinctlabs/flock) and zero-knowledge techniques from **VEIL** (*Dalal, Hemo, Rabinovich, Rothblum*, [ePrint 2026/683](https://eprint.iacr.org/2026/683)).

## Cryptographic Construction

- **Field & Code**: $`\mathbb{F} = \mathbb{F}_{2^{128}}`$ (GHASH polynomial $`x^{128} + x^7 + x^2 + x + 1`$) with Flock's LCH Additive NTT over $`D = \mathrm{span}_{\mathbb{F}_2}\{1, x, \dots, x^{\log_2 N - 1}\}`$.
- **VEIL $`k`$-ZK Code** ($`C : \mathbb{F}^{P + k} \to \mathbb{F}^N`$, VEIL Def. 3.2):
  - Private padding $`p \in \mathbb{F}^k`$ occupies LCH novel-basis degrees $`0 \dots k - 1`$;
  - 256-bit secret prefix $`s \in \mathbb{F}^2`$ ($`P = 2`$) occupies degrees $`k \dots k + P - 1`$.
  - Because $`\{X_0, \dots, X_{k-1}\}`$ spans $`\mathbb{F}[z]_{< k}`$, evaluating on any $`q \le k`$ distinct points induces an exact bijection on $`p`$, making $`C`$ an exact $`k`$-ZK MDS code with minimum distance $`d_{\min} = N - (P + k) + 1`$.
- **Public Key (33 bytes)**: $`\mathsf{pk} = (\text{profile} \;\Vert\; \mathrm{MerkleRoot}_{\text{BLAKE3}}(C(s \Vert p_{\mathrm{pk}})))`$.
- **Sign / Zero-Knowledge Prefix-Reveal (`msg`)**:
  1. Sample fresh reveal padding $`p_{\mathrm{rev}} \in \mathbb{F}^k`$ (forming $`w_{\mathrm{rev}} = (s \Vert p_{\mathrm{rev}})`$ with the **same secret prefix $`s`$**) and fresh VEIL masking vector $`r' \in \mathbb{F}^{P + k}`$.
  2. Encode $`\mathfrak{c}_{\mathrm{rev}} = C(w_{\mathrm{rev}})`$ and $`\mathfrak{c}_{\mathrm{mask}} = C(r')`$ and commit both in a single 2-lane interleaved domain-separated 1-compression BLAKE3 Merkle tree with root $`R_{\mathrm{sig}}`$.
  3. Bind $`(\text{profile}, \mathsf{pk}, R_{\mathrm{sig}}, \mathrm{msg})`$ into the BLAKE3 Fiat-Shamir transcript, grind fold PoW, and sample the VEIL 3-row affine ZK proximity generator $`(\rho_1, \rho_2, 1) \in \mathbb{F}^2 \times \mathbb{F}^\times`$ (last coordinate $`1 \neq 0`$).
  4. Send $`\Delta'_{\mathrm{tail}} = p_{\mathrm{pk}} + p_{\mathrm{rev}} \in \mathbb{F}^k`$ (implicitly $`\Delta' = (0^P \Vert \Delta'_{\mathrm{tail}})`$, since $`s + s = 0`$ in characteristic 2) and $`x' = \rho_1 w_{\mathrm{pk}} + \rho_2 w_{\mathrm{rev}} + r' \in \mathbb{F}^{P + k}`$.
  5. Grind query PoW, sample $`q`$ i.i.d. uniform query indices $`I \in [N]^q`$, deduplicate to $`Q`$, and open only $`\mathfrak{c}_{\mathrm{pk}}[j]`$ ($`j \in Q`$) with deduplicated Merkle multi-proofs against $`\mathsf{pk}`$ and $`R_{\mathrm{sig}}`$. The verifier algebraically reconstructs $`\mathfrak{c}_{\mathrm{rev}}[j]`$ and $`\mathfrak{c}_{\mathrm{mask}}[j]`$, saving 2/3 of opened leaf data.

## Benchmarks (Single Core)

Measured on Apple Silicon (`aarch64`, `PMULL` + 8-way NEON BLAKE3) and single-threaded embedded WebAssembly (`veil-ligerito.html`):

| Profile | Regime (128-bit) | Proof Size | Native KeyGen | Native Sign | Native Verify (Allocs) | WASM Sign | WASM Verify | Max ZK Uses |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **`Udr128`** (default) | Unconditional UDR | **~31.2 KiB** | 0.13 ms | 0.22 ms | **0.12 ms** (0 B) | 8.9 ms | 2.2 ms | 1 |
| **`FastUdr128`** | UDR (0 query PoW) | ~45.6 KiB | 0.22 ms | 0.27 ms | **0.19 ms** (0 B) | **4.2 ms** | 2.5 ms | 1 |
| **`Slim128`** | Johnson-OOD (2 OOD) | **~15.7 KiB** | 0.05 ms | 0.26 ms | **0.06 ms** (0 B) | 7.9 ms | **0.54 ms** | 1 |
| **`Multi4Udr128`** | Unconditional UDR | ~58.5 KiB | 0.45 ms | 0.68 ms | **0.26 ms** (0 B) | 9.3 ms | 4.7 ms | **4** |

## Repository Layout

- `crates/veil-ligerito/` — Bare-metal `#![no_std]` + `alloc` Rust crate (zero external dependencies):
  - `src/field.rs` — `GF(2^128)` (ARM64 `PMULL`, x86-64 `PCLMULQDQ`, 4-bit windowed portable/WASM)
  - `src/ntt.rs` — LCH Additive NTT with replicate-fill fast RS encoding and zero-inversion OOD evaluation
  - `src/blake3.rs` — Single-compression BLAKE3 + 8-way ARM64 NEON SIMD kernel (Merkle + PoW)
  - `src/merkle.rs` — Domain-separated flat BLAKE3 Merkle trees + deduplicated multi-proofs
  - `src/transcript.rs` — BLAKE3 Fiat-Shamir challenger + 8-way NEON PoW grinding
  - `src/protocol.rs` — VEIL-ZK Ligerito prefix-reveal KeyGen, Sign, Verify, and wire codec
  - `src/bin/bench.rs` — Single-core timing, allocation, and proof-size breakdown benchmark
- `crates/veil-ligerito-wasm/` — Minimal zero-dependency `cdylib` WASM exports
- `veil-ligerito.html` — Single self-contained 138 KiB HTML file with embedded WASM (open directly in any desktop or mobile browser, offline!)
- `web/build_html.py` & `web/template.html` — Reproducible single-HTML builder
- `lean/` — Zero-dependency **Lean 4** formal verification (`lake build`, 0 `sorry`s, standard axioms only):
  - `VeilLigerito/Field.lean` — Characteristic-2 finite field & `packZkCoeffs` prefix-cancellation lemmas
  - `VeilLigerito/ZkCode.lean` — Linear codes, Hamming distance, UDR unique decoding, VEIL `ZkCodeEquiv`, `AffineZkPG3`
  - `VeilLigerito/Protocol.lean` — Exact 1-to-1 protocol specification matching `protocol.rs`
  - `VeilLigerito/Completeness.lean` — Theorem 1: Perfect Completeness
  - `VeilLigerito/Soundness.lean` — Theorem 2: VEIL Binding & Prefix-Equality Soundness in the ROM
  - `VeilLigerito/ZeroKnowledge.lean` — Theorem 3A & 3B: Exact VEIL Perfect ZK Bijection (1-use and $`T`$-use!)
  - `VeilLigerito/Parameters.lean` — Theorem 4: Exact arbitrary-precision 128-bit verification of all 4 Rust profiles

## Quick Start

```bash
# Run Rust unit tests & single-core benchmark
RUSTFLAGS="-C target-cpu=native" cargo test --release -p veil-ligerito
RUSTFLAGS="-C target-cpu=native" cargo run --release -p veil-ligerito --bin bench

# Rebuild the self-contained single-file HTML/WASM app
cargo build --release --target wasm32-unknown-unknown -p veil-ligerito-wasm
python3 web/build_html.py
open veil-ligerito.html

# Machine-check all Lean 4 proofs (0 sorrys)
cd lean && lake build
```
