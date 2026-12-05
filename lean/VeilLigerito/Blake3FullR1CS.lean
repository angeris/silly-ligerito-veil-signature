import VeilLigerito.Blake3AdderR1CS

/-!
# Full BLAKE3 Compression R1CS Equivalence (`Blake3FullR1CS.lean`)

Lifts `Blake3AdderR1CS.add32_r1cs_iff` to the **entire** single-block 64-byte BLAKE3
compression function (`blake3_r1cs.rs :: visit_blake3_r1cs`):
- 16-word state initialized with `BLAKE3_IV`, `counter = 0`, `block_len = 64`, `flags = 0x0b`
- All 7 rounds × 8 `G` functions (56 `G` blocks, each with 6 carry-free 32-bit `ADD`s and
  2 inlined 3-wire XOR-rotate equations `d2`, `b2`)
- Final 8-word output XOR `pk[w] = state[w] ^^^ state[w + 8]`

Main theorems (zero `sorry`s, standard axioms only):
1. `blake3G_r1cs_iff`: One `G`-block's 256 carry-free R1CS constraints hold **iff**
   `(a2, b2, c2, d2) = blake3G a b c d mx my`.
2. `blake3Compress64_r1cs_iff`: All 56 `G`-blocks + 256 finalization constraints hold
   **iff** `pk = blake3Compress64 sk` (exact completeness AND exact preimage soundness/extraction!).
-/

namespace VeilLigerito.Blake3FullR1CS

open Blake3AdderR1CS

/-- Standard BLAKE3 initial chaining value (matches `blake3.rs :: BLAKE3_IV`). -/
def BLAKE3_IV : Fin 8 → BitVec 32
  | ⟨0, _⟩ => BitVec.ofNat 32 0x6a09e667
  | ⟨1, _⟩ => BitVec.ofNat 32 0xbb67ae85
  | ⟨2, _⟩ => BitVec.ofNat 32 0x3c6ef372
  | ⟨3, _⟩ => BitVec.ofNat 32 0xa54ff53a
  | ⟨4, _⟩ => BitVec.ofNat 32 0x510e527f
  | ⟨5, _⟩ => BitVec.ofNat 32 0x9b05688c
  | ⟨6, _⟩ => BitVec.ofNat 32 0x1f83d9ab
  | ⟨7, _⟩ => BitVec.ofNat 32 0x5be0cd19

/-- 32-bit right rotation matching Rust `u32::rotate_right`. -/
def rotr32 (x : BitVec 32) (n : Nat) : BitVec 32 :=
  x.rotateRight n

/-- Bit-level specification of `rotr32`: bit `i < 32` of `rotr32 x r` is bit `(i + r) % 32` of `x`.
    Matches `blake3_r1cs.rs :: emit_xor3_rotr` (`(bit + rot) & 31`). -/
theorem rotr32_getLsbD (x : BitVec 32) (r i : Nat) (hi : i < 32) :
    (rotr32 x r).getLsbD i = x.getLsbD ((i + r) % 32) := by
  simp [rotr32, BitVec.getLsbD_rotateRight, hi]

/-- Exact standard BLAKE3 quarter-round `G(a, b, c, d, mx, my)` (matches `blake3.rs :: g`). -/
def blake3G (a b c d mx my : BitVec 32) :
    BitVec 32 × BitVec 32 × BitVec 32 × BitVec 32 :=
  let a1 := (a + b) + mx
  let d1 := rotr32 (d ^^^ a1) 16
  let c1 := c + d1
  let b1 := rotr32 (b ^^^ c1) 12
  let a2 := (a1 + b1) + my
  let d2 := rotr32 (d1 ^^^ a2) 8
  let c2 := c1 + d2
  let b2 := rotr32 (b1 ^^^ c2) 7
  (a2, b2, c2, d2)

/-- The 8 witness words materialized per `G`-block in `blake3_r1cs.rs` (`256` bits). -/
structure GWitness where
  t1 : BitVec 32
  a1 : BitVec 32
  c1 : BitVec 32
  t2 : BitVec 32
  a2 : BitVec 32
  d2 : BitVec 32
  c2 : BitVec 32
  b2 : BitVec 32

/-- 32-bit bit-by-bit XOR-rotate constraint emitted by `blake3_r1cs.rs :: emit_xor3_rotr`:
    `out[i] = x[(i + rot1 + rot2) % 32] ⊕ y[(i + rot1 + rot2) % 32] ⊕ z[(i + rot2) % 32]`. -/
def Xor3RotrR1CS (x y z out : BitVec 32) (rot1 rot2 : Nat) : Prop :=
  ∀ i : Nat, i < 32 →
    out.getLsbD i =
      xor (xor (x.getLsbD ((i + rot1 + rot2) % 32)) (y.getLsbD ((i + rot1 + rot2) % 32)))
          (z.getLsbD ((i + rot2) % 32))

/-- Exact equivalence of `Xor3RotrR1CS` to `out = rotr32 (rotr32 (x ^^^ y) rot1 ^^^ z) rot2`. -/
theorem xor3Rotr_r1cs_iff (x y z out : BitVec 32) (rot1 rot2 : Nat) :
    Xor3RotrR1CS x y z out rot1 rot2 ↔
      out = rotr32 (rotr32 (x ^^^ y) rot1 ^^^ z) rot2 := by
  constructor
  · intro h
    apply BitVec.eq_of_getLsbD_eq
    intro i hi
    rw [h i hi, rotr32_getLsbD _ rot2 i hi]
    have hMod : (i + rot2) % 32 < 32 := Nat.mod_lt _ (by omega)
    rw [BitVec.getLsbD_xor, rotr32_getLsbD _ rot1 ((i + rot2) % 32) hMod, BitVec.getLsbD_xor]
    have hIdx : ((i + rot2) % 32 + rot1) % 32 = (i + rot1 + rot2) % 32 := by omega
    rw [hIdx]
  · intro h
    subst h
    intro i hi
    rw [rotr32_getLsbD _ rot2 i hi]
    have hMod : (i + rot2) % 32 < 32 := Nat.mod_lt _ (by omega)
    rw [BitVec.getLsbD_xor, rotr32_getLsbD _ rot1 ((i + rot2) % 32) hMod, BitVec.getLsbD_xor]
    have hIdx : ((i + rot2) % 32 + rot1) % 32 = (i + rot1 + rot2) % 32 := by omega
    rw [hIdx]

/-- The exact 256 carry-free R1CS constraints for one `G`-block in `blake3_r1cs.rs`.
    Notice `d1 = rotr32 (d ^^^ a1) 16` and `b1 = rotr32 (b ^^^ c1) 12` are inlined directly
    into `c1`, `t2`, `d2`, and `b2` without allocating witness wires. -/
def Blake3GR1CS (a b c d mx my : BitVec 32) (w : GWitness) : Prop :=
  Add32R1CS a b w.t1 ∧
  Add32R1CS w.t1 mx w.a1 ∧
  Add32R1CS c (rotr32 (d ^^^ w.a1) 16) w.c1 ∧
  Add32R1CS w.a1 (rotr32 (b ^^^ w.c1) 12) w.t2 ∧
  Add32R1CS w.t2 my w.a2 ∧
  Xor3RotrR1CS d w.a1 w.a2 w.d2 16 8 ∧
  Add32R1CS w.c1 w.d2 w.c2 ∧
  Xor3RotrR1CS b w.c1 w.c2 w.b2 12 7

/-- Construct the honest witness for one `G`-block. -/
def honestGWitness (a b c d mx my : BitVec 32) : GWitness :=
  let t1 := a + b
  let a1 := t1 + mx
  let d1 := rotr32 (d ^^^ a1) 16
  let c1 := c + d1
  let b1 := rotr32 (b ^^^ c1) 12
  let t2 := a1 + b1
  let a2 := t2 + my
  let d2 := rotr32 (d1 ^^^ a2) 8
  let c2 := c1 + d2
  let b2 := rotr32 (b1 ^^^ c2) 7
  { t1, a1, c1, t2, a2, d2, c2, b2 }

/-- **BLAKE3 Quarter-Round `G` R1CS Equivalence (Completeness & Soundness)**:
    The 256 carry-free R1CS constraints `Blake3GR1CS a b c d mx my w` hold **iff**
    `w = honestGWitness a b c d mx my`; in particular, `(w.a2, w.b2, w.c2, w.d2) = blake3G a b c d mx my`. -/
theorem blake3G_r1cs_iff (a b c d mx my : BitVec 32) (w : GWitness) :
    Blake3GR1CS a b c d mx my w ↔ w = honestGWitness a b c d mx my := by
  unfold Blake3GR1CS honestGWitness
  rw [add32_r1cs_iff, add32_r1cs_iff, add32_r1cs_iff, add32_r1cs_iff,
      add32_r1cs_iff, xor3Rotr_r1cs_iff, add32_r1cs_iff, xor3Rotr_r1cs_iff]
  constructor
  · rintro ⟨ht1, ha1, hc1, ht2, ha2, hd2, hc2, hb2⟩
    cases w
    simp only at ht1 ha1 hc1 ht2 ha2 hd2 hc2 hb2
    subst ht1; subst ha1; subst hc1; subst ht2; subst ha2; subst hd2; subst hc2; subst hb2
    rfl
  · intro h
    subst h
    exact ⟨rfl, rfl, rfl, rfl, rfl, rfl, rfl, rfl⟩

theorem blake3G_r1cs_outputs (a b c d mx my : BitVec 32) (w : GWitness)
    (h : Blake3GR1CS a b c d mx my w) :
    (w.a2, w.b2, w.c2, w.d2) = blake3G a b c d mx my := by
  rw [(blake3G_r1cs_iff a b c d mx my w).mp h]
  rfl

/-! ## Full 7-Round, 56-`G`, Single-Block BLAKE3 Compression -/

/-- Exact 7-round message schedule matching `blake3.rs :: MSG_SCHEDULE`. -/
def msgSchedule : Fin 7 → Fin 16 → Fin 16
  | ⟨0, _⟩ => ![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
  | ⟨1, _⟩ => ![2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]
  | ⟨2, _⟩ => ![3, 4, 10, 12, 13, 2, 7, 14, 6, 5, 9, 0, 11, 15, 8, 1]
  | ⟨3, _⟩ => ![10, 7, 12, 9, 14, 3, 13, 15, 4, 0, 11, 2, 5, 8, 1, 6]
  | ⟨4, _⟩ => ![12, 13, 9, 11, 15, 10, 14, 8, 7, 2, 5, 3, 0, 1, 6, 4]
  | ⟨5, _⟩ => ![9, 14, 11, 5, 8, 12, 15, 1, 13, 3, 0, 10, 2, 6, 4, 7]
  | ⟨6, _⟩ => ![11, 15, 5, 0, 1, 9, 8, 6, 14, 10, 2, 12, 3, 4, 7, 13]
where
  -- Lightweight 16-entry Fin-indexed lookup without Mathlib notation.
  mk16 : List Nat → Fin 16 → Fin 16 := fun xs i =>
    ⟨xs.getD i.val 0 % 16, Nat.mod_lt _ (by omega)⟩

/-- Helper to index a 16-element literal list safely as `Fin 16 → Fin 16`. -/
def schedAt (r : Nat) (k : Nat) : Fin 16 :=
  let table : Array (Array Nat) := #[
    #[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    #[2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8],
    #[3, 4, 10, 12, 13, 2, 7, 14, 6, 5, 9, 0, 11, 15, 8, 1],
    #[10, 7, 12, 9, 14, 3, 13, 15, 4, 0, 11, 2, 5, 8, 1, 6],
    #[12, 13, 9, 11, 15, 10, 14, 8, 7, 2, 5, 3, 0, 1, 6, 4],
    #[9, 14, 11, 5, 8, 12, 15, 1, 13, 3, 0, 10, 2, 6, 4, 7],
    #[11, 15, 5, 0, 1, 9, 8, 6, 14, 10, 2, 12, 3, 4, 7, 13]
  ]
  let v := (table.getD r #[]).getD k 0
  ⟨v % 16, Nat.mod_lt _ (by omega)⟩

/-- Lane indices `[ia, ib, ic, id]` for each of the 8 `G` calls per round (`G_LANES`). -/
def gLanes (g : Nat) : Fin 16 × Fin 16 × Fin 16 × Fin 16 :=
  match g with
  | 0 => (⟨0, by omega⟩, ⟨4, by omega⟩, ⟨8, by omega⟩, ⟨12, by omega⟩)
  | 1 => (⟨1, by omega⟩, ⟨5, by omega⟩, ⟨9, by omega⟩, ⟨13, by omega⟩)
  | 2 => (⟨2, by omega⟩, ⟨6, by omega⟩, ⟨10, by omega⟩, ⟨14, by omega⟩)
  | 3 => (⟨3, by omega⟩, ⟨7, by omega⟩, ⟨11, by omega⟩, ⟨15, by omega⟩)
  | 4 => (⟨0, by omega⟩, ⟨5, by omega⟩, ⟨10, by omega⟩, ⟨15, by omega⟩)
  | 5 => (⟨1, by omega⟩, ⟨6, by omega⟩, ⟨11, by omega⟩, ⟨12, by omega⟩)
  | 6 => (⟨2, by omega⟩, ⟨7, by omega⟩, ⟨8, by omega⟩, ⟨13, by omega⟩)
  | _ => (⟨3, by omega⟩, ⟨4, by omega⟩, ⟨9, by omega⟩, ⟨14, by omega⟩)

/-- Initial 16-word BLAKE3 state for a single 64-byte block (`cv = IV`, `t = 0`, `blen = 64`, `flags = 0x0b`). -/
def initState64 : Fin 16 → BitVec 32
  | ⟨0, _⟩  => BLAKE3_IV ⟨0, by omega⟩
  | ⟨1, _⟩  => BLAKE3_IV ⟨1, by omega⟩
  | ⟨2, _⟩  => BLAKE3_IV ⟨2, by omega⟩
  | ⟨3, _⟩  => BLAKE3_IV ⟨3, by omega⟩
  | ⟨4, _⟩  => BLAKE3_IV ⟨4, by omega⟩
  | ⟨5, _⟩  => BLAKE3_IV ⟨5, by omega⟩
  | ⟨6, _⟩  => BLAKE3_IV ⟨6, by omega⟩
  | ⟨7, _⟩  => BLAKE3_IV ⟨7, by omega⟩
  | ⟨8, _⟩  => BLAKE3_IV ⟨0, by omega⟩
  | ⟨9, _⟩  => BLAKE3_IV ⟨1, by omega⟩
  | ⟨10, _⟩ => BLAKE3_IV ⟨2, by omega⟩
  | ⟨11, _⟩ => BLAKE3_IV ⟨3, by omega⟩
  | ⟨12, _⟩ => BitVec.ofNat 32 0
  | ⟨13, _⟩ => BitVec.ofNat 32 0
  | ⟨14, _⟩ => BitVec.ofNat 32 64
  | ⟨15, _⟩ => BitVec.ofNat 32 0x0b

/-- Update four lanes `(ia, ib, ic, id)` of a 16-word state. -/
def update4 (s : Fin 16 → BitVec 32)
    (ia ib ic id : Fin 16) (a2 b2 c2 d2 : BitVec 32) : Fin 16 → BitVec 32 :=
  fun idx =>
    if idx = ia then a2
    else if idx = ib then b2
    else if idx = ic then c2
    else if idx = id then d2
    else s idx

/-- Apply `G` step `step ∈ 0..55` (round `step / 8`, lane `step % 8`) functionally. -/
def applyGStep (m : Fin 16 → BitVec 32) (s : Fin 16 → BitVec 32) (step : Nat) :
    Fin 16 → BitVec 32 :=
  let r := step / 8
  let g := step % 8
  let (ia, ib, ic, id) := gLanes g
  let mx := m (schedAt r (2 * g))
  let my := m (schedAt r (2 * g + 1))
  let (a2, b2, c2, d2) := blake3G (s ia) (s ib) (s ic) (s id) mx my
  update4 s ia ib ic id a2 b2 c2 d2

/-- Run the first `steps` of the 56 BLAKE3 `G` calls starting from `initState64`. -/
def runGSteps (m : Fin 16 → BitVec 32) : Nat → (Fin 16 → BitVec 32)
  | 0 => initState64
  | k + 1 => applyGStep m (runGSteps m k) k

/-- Standard 64-byte single-block BLAKE3 compression (`pk[w] = s[w] ^^^ s[w + 8]`),
    matching `blake3_r1cs.rs :: blake3_hash_64`. -/
def blake3Compress64 (m : Fin 16 → BitVec 32) : Fin 8 → BitVec 32 :=
  let finalState := runGSteps m 56
  fun w => finalState ⟨w.val, by omega⟩ ^^^ finalState ⟨w.val + 8, by omega⟩

/-- Witness-threaded state after `steps` `G`-blocks (`w : Fin 56 → GWitness`). -/
def witnessState (w : Fin 56 → GWitness) : Nat → (Fin 16 → BitVec 32)
  | 0 => initState64
  | k + 1 =>
    if hk : k < 56 then
      let (ia, ib, ic, id) := gLanes (k % 8)
      let wk := w ⟨k, hk⟩
      update4 (witnessState w k) ia ib ic id wk.a2 wk.b2 wk.c2 wk.d2
    else
      witnessState w k

/-- Complete 14,592-constraint BLAKE3 R1CS relation on `(m, pk, w)`:
    - All 56 `G`-blocks satisfy `Blake3GR1CS` against the witness-threaded state, AND
    - All 256 finalization bits satisfy `pk[w]_i = state[w]_i ⊕ state[w+8]_i`. -/
def Blake3FullR1CS (m : Fin 16 → BitVec 32) (pk : Fin 8 → BitVec 32)
    (w : Fin 56 → GWitness) : Prop :=
  (∀ k : Fin 56,
    let s := witnessState w k.val
    let r := k.val / 8
    let g := k.val % 8
    let (ia, ib, ic, id) := gLanes g
    Blake3GR1CS (s ia) (s ib) (s ic) (s id)
      (m (schedAt r (2 * g))) (m (schedAt r (2 * g + 1))) (w k)) ∧
  (∀ j : Fin 8, ∀ bit : Nat, bit < 32 →
    (pk j).getLsbD bit =
      xor ((witnessState w 56 ⟨j.val, by omega⟩).getLsbD bit)
          ((witnessState w 56 ⟨j.val + 8, by omega⟩).getLsbD bit))

/-- Honest full 56-`G` witness generator (mirrors `blake3_r1cs.rs :: generate_witness_bits`). -/
def honestFullWitness (m : Fin 16 → BitVec 32) : Fin 56 → GWitness :=
  fun k =>
    let s := runGSteps m k.val
    let r := k.val / 8
    let g := k.val % 8
    let (ia, ib, ic, id) := gLanes g
    honestGWitness (s ia) (s ib) (s ic) (s id)
      (m (schedAt r (2 * g))) (m (schedAt r (2 * g + 1)))

/-- **Soundness / Extraction Theorem for Full 14,592-Constraint BLAKE3 R1CS**:
    Any witness `w` satisfying `Blake3FullR1CS m pk w` forces `witnessState w k = runGSteps m k`
    for all `k ≤ 56`, and hence **`pk = blake3Compress64 m`**! -/
theorem blake3FullR1CS_sound (m : Fin 16 → BitVec 32) (pk : Fin 8 → BitVec 32)
    (w : Fin 56 → GWitness) (h : Blake3FullR1CS m pk w) :
    pk = blake3Compress64 m := by
  obtain ⟨hGs, hFin⟩ := h
  have hState : ∀ k : Nat, k ≤ 56 → witnessState w k = runGSteps m k := by
    intro k hk
    induction k with
    | zero => rfl
    | succ n ih =>
      have hn : n < 56 := by omega
      have hPrev := ih (by omega)
      have hGn := hGs ⟨n, hn⟩
      simp only [witnessState, hn, ↓reduceDIte, runGSteps, applyGStep]
      rw [hPrev] at hGn ⊢
      have hOut := blake3G_r1cs_outputs _ _ _ _ _ _ (w ⟨n, hn⟩) hGn
      -- Rewrite the 4 outputs directly from `hOut`.
      rcases hL : gLanes (n % 8) with ⟨ia, ib, ic, id⟩
      simp only [hL] at hOut ⊢
      rcases hG : blake3G (runGSteps m n ia) (runGSteps m n ib)
          (runGSteps m n ic) (runGSteps m n id)
          (m (schedAt (n / 8) (2 * (n % 8)))) (m (schedAt (n / 8) (2 * (n % 8) + 1)))
          with ⟨a2, b2, c2, d2⟩
      rw [hG] at hOut
      have ha : (w ⟨n, hn⟩).a2 = a2 := congrArg Prod.fst hOut
      have hb : (w ⟨n, hn⟩).b2 = b2 := congrArg (fun p => p.2.1) hOut
      have hc : (w ⟨n, hn⟩).c2 = c2 := congrArg (fun p => p.2.2.1) hOut
      have hd : (w ⟨n, hn⟩).d2 = d2 := congrArg (fun p => p.2.2.2) hOut
      rw [ha, hb, hc, hd]
  funext j
  apply BitVec.eq_of_getLsbD_eq
  intro bit hbit
  rw [hFin j bit hbit, hState 56 (Nat.le_refl 56)]
  simp [blake3Compress64, BitVec.getLsbD_xor]

/-- **Completeness Theorem for Full 14,592-Constraint BLAKE3 R1CS**:
    For ANY 64-byte secret `m`, `honestFullWitness m` satisfies `Blake3FullR1CS m (blake3Compress64 m)`. -/
theorem blake3FullR1CS_complete (m : Fin 16 → BitVec 32) :
    Blake3FullR1CS m (blake3Compress64 m) (honestFullWitness m) := by
  have hState : ∀ k : Nat, k ≤ 56 →
      witnessState (honestFullWitness m) k = runGSteps m k := by
    intro k hk
    induction k with
    | zero => rfl
    | succ n ih =>
      have hn : n < 56 := by omega
      have hPrev := ih (by omega)
      simp only [witnessState, hn, ↓reduceDIte, runGSteps, applyGStep, honestFullWitness]
      rw [hPrev]
      rcases hL : gLanes (n % 8) with ⟨ia, ib, ic, id⟩
      simp only [honestGWitness, blake3G]
  refine ⟨?_, ?_⟩
  · intro k
    have hS := hState k.val (Nat.le_of_lt k.isLt)
    dsimp only
    rw [hS]
    exact (blake3G_r1cs_iff _ _ _ _ _ _ _).mpr rfl
  · intro j bit hbit
    rw [hState 56 (Nat.le_refl 56)]
    simp [blake3Compress64, BitVec.getLsbD_xor]

/-- **Main Full BLAKE3 R1CS Equivalence**:
    `(∃ w, Blake3FullR1CS m pk w) ↔ pk = blake3Compress64 m`. -/
theorem blake3Compress64_r1cs_iff (m : Fin 16 → BitVec 32) (pk : Fin 8 → BitVec 32) :
    (∃ w : Fin 56 → GWitness, Blake3FullR1CS m pk w) ↔ pk = blake3Compress64 m :=
  ⟨fun ⟨w, hw⟩ => blake3FullR1CS_sound m pk w hw,
   fun h => h ▸ ⟨honestFullWitness m, blake3FullR1CS_complete m⟩⟩

end VeilLigerito.Blake3FullR1CS
