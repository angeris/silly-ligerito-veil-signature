# Is this slop?

Yes.

# VEIL-Ligerito: Stateless Unconditionally-ZK BLAKE3-Preimage Signatures

A bare-metal, zero-dependency Rust (`#![no_std]` + `alloc`) **stateless, unbounded-use, unconditionally zero-knowledge** hash-preimage signature scheme built from:

1. **Standard BLAKE3 Preimage Circuit** — a 14,592-constraint carry-free binary R1CS for one full 7-round, 56-G BLAKE3 compression (`pk = BLAKE3(sk)` for a 64-byte secret `sk`, producing a standard 32-byte BLAKE3 digest!).
2. **Succinct Labs' Flock** (`succinctlabs/flock`) primitives — `GF(2^128)` GHASH field arithmetic (ARM64 `PMULL` / x86-64 `PCLMULQDQ` / portable WASM), LCH Additive NTT over binary subspaces, and 8-way interleaved ARM64 NEON BLAKE3 Merkle commitments + PoW grinding.
3. **Full VEIL Unconditional Zero-Knowledge Compiler** (Dalal-Hemo-Rabinovich-Rothblum, *VEIL: Lightweight Zero-Knowledge for Hash-Based Multilinear Proof Systems*, ePrint 2026/683) — implementing **every layer** of the paper: `ZkMultilinearPCS` (Lemma 4.7), `ZkIntermediateCompilation` (Lemma 4.3), `ZkR1CSEval` (Lemma 3.9), `ZkDotProduct` (Lemma 3.4), and `ZkHadamard` (Lemma 3.6) with a multiplicative $`k`$-ZK Reed-Solomon code $`C_{\mathrm{had}}`$ and product code $`C^\star`$.
4. **Machine-Checked Lean 4 Formal Proofs** — pure Lean 4.36 (zero external deps, zero `sorry`s, standard axioms only) covering the carry-free 32-bit BLAKE3 adder R1CS equivalence, VEIL Lemma 3.9's $`(r, s, t)`$ bijection in characteristic 2, shifted Zerocheck equivalence, 4-lane mask reconstruction, **unbounded multi-signature unconditional ZK**, concrete 128-bit proven-UDR parameter verification, Merkle multi-proof soundness, and bit-exact `GF(2^128)` / LCH NTT cross-checks.
5. **Single-File Embedded WASM Demo** — live at **[angeris.github.io/silly-ligerito-veil-signature](https://angeris.github.io/silly-ligerito-veil-signature/)** (and offline in [`veil-ligerito.html`](veil-ligerito.html)), with zero external scripts or network calls.

---

## Cryptographic Construction (v2: Circuit-Based Stateless VEIL-ZK)

Unlike v1 (a circuit-free prefix-reveal scheme whose fixed RS commitment in `pk` capped unconditional ZK to $`\lfloor k/q \rfloor`$ uses), v2 proves knowledge of a genuine BLAKE3 preimage inside a fresh per-signature VEIL commitment:

- **KeyGen (`1.0 µs`, 33-byte Public Key)**:
  - Sample a uniform 64-byte secret preimage $`\mathsf{sk} \in \{0,1\}^{512}`$.
  - Public key is $`\mathsf{pk} = (\text{profile} \parallel \mathrm{BLAKE3}(\mathsf{sk}))`$ (the standard 32-byte single-block BLAKE3 digest with $`\mathrm{cv} = \mathrm{IV}`$, $`t = 0`$, $`\mathrm{blen} = 64`$, $`\mathrm{flags} = \mathtt{0x0b}`$).
  - Because `pk` is a plain BLAKE3 digest and every signature generates fresh VEIL randomness, a single `pk` supports **unbounded stateless signatures** with **exact 0-leakage unconditional zero-knowledge**.
- **Ultra-Sparse Carry-Free BLAKE3 R1CS (`15,105` active wires $`\le 2^{14}`$, `14,592` constraints)**:
  - For each 32-bit addition $`s = (x + y) \bmod 2^{32}`$, we never materialize carry wires; instead, implicit carries $`c_i := s_i \oplus x_i \oplus y_i`$ are constrained by 32 sparse quadratic equations:
    - Row 0: $`(x_0 \oplus y_0) \cdot 1 = s_0`$, Row 1: $`x_0 \cdot y_0 = s_1 \oplus x_1 \oplus y_1`$,
    - Rows $`i+1`$ ($`1 \le i \le 30`$): $`(s_i \oplus y_i)(s_i \oplus x_i) = (s_{i+1} \oplus x_{i+1} \oplus y_{i+1}) \oplus (s_i \oplus x_i \oplus y_i)`$.
  - Inlining the 2-wire XOR-rotates $`d_1 = (d \oplus a_1) \ggg 16`$ and $`b_1 = (b \oplus c_1) \ggg 12`$ shrinks each `G` function to `256` wires & `256` constraints (`56 × 256 + 256 = 14,592` rows, ~85K total nonzeros, streamed on the fly with zero matrix heap allocation).
- **Exposed Base PIOP (`s = 92` exposed field elements)**:
  - **14-round Zerocheck** (degree 3) over $`\{0,1\}^{14}`$ proving $`A z \circ B z + C z + \gamma \cdot z(z + 1) = 0`$ (simultaneously enforcing R1CS satisfaction and booleanity $`z \in \{0,1\}^{2^{14}}`$).
  - **14-round Lincheck** (degree 2) batching $`A^T \mathrm{eq}(r)`$, $`B^T \mathrm{eq}(r)`$, $`C^T \mathrm{eq}(r)`$, $`\mathrm{eq}(r)`$, and the public-input pinning functional $`q_{\mathrm{pub}}(\beta)`$ (pinning $`z_0 = 1`$ and $`z_{1..257} = \mathsf{pk}`$ bits) into a single multilinear evaluation $`\hat{z}(r') = v'_z`$.
  - **VEIL `ZkMultilinearPCS` (Lemma 4.7)**: reshapes $`z`$ as $`16`$ data rows $`\times`$ $`1{,}024`$ columns + $`1`$ uniform random masking row $`f_{16}`$, each padded with $`k \ge q`$ low-degree LCH coefficients and RS-encoded over $`D`$ ($`N = 8{,}192`$).
- **VEIL `ZkIntermediateCompilation` (Lemma 4.3) + `ZkR1CSEval` (Lemma 3.9)**:
  - Before round 0, the prover commits a uniform hiding vector $`h \in \mathbb{F}^{92}`$ alongside its **only 2 quadratic products** $`p_1 = h_A h_B`$ and $`p_2 = h_z^2`$, padded with VEIL's $`(r, s, r+1, t, rs, (r+1)t)`$ bijection tuple ($`w' \in \mathbb{F}^{100}`$, $`a,b,c \in \mathbb{F}^4`$).
  - Every exposed PIOP message is masked as $`v' = v + h`$ (uniform random!) before Fiat-Shamir absorption.
  - Because `h` is pre-committed and only 2 quadratic terms appear in the shifted verifier check circuit, all 4 shifted verifier equations (Zerocheck, Lincheck, `ZkMultilinearPCS` evaluation, and `ZkMultilinearPCS` fold) reduce to **linear equations on $`w'`$** batched into VEIL's `ZkDotProduct` (Lemma 3.4) + length-4 `ZkHadamard` (Lemma 3.6) using the systematic multiplicative $`k`$-ZK code $`C_{\mathrm{had}}(v, R)[j] = \sum_{i<4} v_i L_i(\omega_j) + Z_A(\omega_j) P_R(\omega_j)`$ and product code $`C^\star = \mathrm{RS}[D, 2(4+k)-1]`$.
- **Unified 24-Lane BLAKE3 Merkle Tree**:
  - All 24 codeword lanes (17 witness + 7 VEIL `ZkR1CSEval`) share one $`N = 8{,}192`$ BLAKE3 Merkle tree built with an 8-way interleaved ARM64 NEON 6-block leaf kernel.
  - Per queried column, the prover transmits only 20 lanes and the verifier algebraically reconstructs all 4 masking lanes ($`\mathrm{wit}_{16}`$, $`r_{\mathrm{dot}}`$, $`r_+`$, $`r_\times`$).

---

## Benchmarks (Single Core)

Measured on Apple Silicon (`aarch64`, ARM64 `PMULL` + 8-way NEON BLAKE3) and single-threaded embedded WebAssembly (Node.js V8, portable `F128` + scalar BLAKE3). Both profiles achieve **128-bit proven Unique-Decoding-Radius** soundness (zero conjectures) and **unbounded unconditional VEIL ZK**.

| Profile | $`N`$ | $`k_{\mathrm{pad}}`$ | $`q`$ | PoW (Fold / Query) | Proof Size | Native KeyGen | Native Sign | Native Verify (Allocs) | WASM Sign | WASM Verify |
|---|---:|---:|---:|---|---:|---:|---:|---:|---:|---:|
| **`SecureUdr128`** (default) | 8,192 | 144 | 139 | 14b / 16b | **95.47 KiB** (`97,765 B`) | **1.00 µs** | **5.75 ms** | **1.44 ms** (`0` allocs) | **141.5 ms** | **33.8 ms** |
| **`CompactUdr128`** | 8,192 | 136 | 134 | 14b / 20b | **92.94 KiB** (`95,173 B`) | **0.83 µs** | **17.79 ms** | **1.37 ms** (`0` allocs) | **223.6 ms** | **33.9 ms** |

Proof size breakdown (`SecureUdr128`, `97,765 B`):
- Header + masked PIOP ($`v' \in \mathbb{F}^{92}`$ + scalars): `1,621 B` (`1.7%`)
- Witness `ZkMultilinearPCS` fold ($`g_{\mathrm{data}} \in \mathbb{F}^{1024}`$, $`g_{\mathrm{pad}} \in \mathbb{F}^{144}`$): `18,688 B` (`19.1%`)
- VEIL `ZkR1CSEval` fold ($`x'_{\mathrm{dot}}, x'_{\mathrm{had}}, \Phi`$): `10,992 B` (`11.2%`)
- Opened leaf lanes (`138` unique queries $`\times`$ `20` lanes; `4` lanes reconstructed): `44,160 B` (`45.2%`)
- Deduplicated BLAKE3 Merkle multi-proof (`697` sibling hashes): `22,304 B` (`22.8%`)

---

## Machine-Checked Lean 4 Formal Verification

Built with pure **Lean 4.36.0** (`lean/`, 32/32 build jobs, **0 `sorry`s**, **0 non-standard axioms** — certified via `#print axioms` in [`lean/VeilLigerito.lean`](lean/VeilLigerito.lean)):

| Module | Machine-Checked Theorems | Axioms |
|---|---|---|
| [`Blake3AdderR1CS.lean`](lean/VeilLigerito/Blake3AdderR1CS.lean) | `add32_r1cs_iff`: exact equivalence of our 32 carry-free `GF(2)` R1CS constraints to modular `BitVec 32` addition $`s = (x + y) \bmod 2^{32}`$ | standard (`propext`, `Classical.choice`, `Quot.sound`) |
| [`VeilCompilerV2.lean`](lean/VeilLigerito/VeilCompilerV2.lean) | `veil_rst_bijection` (VEIL Lemma 3.9 $`(r,s,t)`$ bijection in char 2), `shifted_zerocheck_identity` (2-gate shifted Zerocheck), `four_lane_reconstruction_iff` (4-lane mask reconstruction), `veil_v2_unbounded_multi_sig_zk` (**unbounded $`T`$-signature unconditional ZK under one fixed `pk`**) | **none** (algebraic theorems) / standard (`Classical.choice`, `Quot.sound`) |
| [`ParametersV2.lean`](lean/VeilLigerito/ParametersV2.lean) | `secureUdr128_v2_verified`, `compactUdr128_v2_verified`: exact integer-arithmetic `decide` proofs of $`q \le k_{\mathrm{pad}}`$, $`\delta < \Delta/2`$ for $`C_{\mathrm{wit}}, C_{\mathrm{dot}}, C^\star`$, $`((N-\delta)/N)^q \cdot 2^{-\text{qpow}} < 2^{-128}`$, and $`N < 2^{\text{fpow}}`$ | **none** (pure kernel `decide`) |
| [`MerkleVerify.lean`](lean/VeilLigerito/MerkleVerify.lean) | `verifyMulti_sound`: deduplicated batch Merkle multi-proof completeness and collision-resistance soundness | standard |
| [`ConcreteFieldNtt.lean`](lean/VeilLigerito/ConcreteFieldNtt.lean) & [`CrossCheck.lean`](lean/VeilLigerito/CrossCheck.lean) | `BitVec 128` GHASH `GF(2^128)` arithmetic, LCH Additive NTT linearity, and bit-exact cross-check against Rust `F128` / `AdditiveNtt` | standard |
| [`Completeness.lean`](lean/VeilLigerito/Completeness.lean), [`Soundness.lean`](lean/VeilLigerito/Soundness.lean), [`ZeroKnowledge.lean`](lean/VeilLigerito/ZeroKnowledge.lean), [`VerifierImpl.lean`](lean/VeilLigerito/VerifierImpl.lean) | Retained v1 PCS/Merkle/verifier-refinement proofs | standard |

**Trusted Computing Base (honest scope):**
- The Rust compiler/implementation correspondence (e.g., `blake3_r1cs.rs` wiring of the 56 `G` calls and `protocol.rs` Fiat-Shamir orchestration) is tested empirically and cross-checked on concrete vectors rather than formally extracted from Rust MIR.
- Standard cryptographic assumptions: BLAKE3 modeled as a collision-resistant random oracle (Fiat-Shamir + Merkle binding + preimage resistance of `pk = BLAKE3(sk)`), plus standard sumcheck / Schwartz-Zippel and proximity-generator bounds at UDR.

---

## Quick Start

```bash
# Run all Rust unit, R1CS, VEIL Hadamard/product-code, stateless signing, and tamper tests
cargo test --release -p veil-ligerito

# Run single-core native benchmark (Apple Silicon PMULL + 8-way NEON BLAKE3)
cargo run --release -p veil-ligerito --bin bench

# Rebuild embedded WebAssembly & standalone HTML demo (veil-ligerito.html + docs/index.html)
cargo build --release --target wasm32-unknown-unknown -p veil-ligerito-wasm
python3 web/build_html.py

# Check all Lean 4 formal proofs (requires elan / lean 4.36.0)
lake --dir lean build
```
