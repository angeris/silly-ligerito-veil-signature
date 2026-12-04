import VeilLigerito.Field
import VeilLigerito.ZkCode
import VeilLigerito.Protocol
import VeilLigerito.Completeness
import VeilLigerito.Soundness
import VeilLigerito.ZeroKnowledge
import VeilLigerito.Parameters

/-!
# VEIL-Ligerito Prefix-Reveal Signature Scheme — Top-Level Verified Summary

Importing this root module type-checks every theorem in the project and prints the exact
axioms used by each main theorem (`#print axioms`), certifying zero `sorry`s and zero
non-standard axioms.
-/

#print axioms VeilLigerito.Completeness.completeness
#print axioms VeilLigerito.Soundness.unique_bound_preimages
#print axioms VeilLigerito.Soundness.wrong_prefix_disagreement_bound
#print axioms VeilLigerito.Soundness.veil_prefix_soundness
#print axioms VeilLigerito.ZeroKnowledge.perfect_zk_single_use
#print axioms VeilLigerito.ZeroKnowledge.perfect_zk_multi_use
#print axioms VeilLigerito.Parameters.udr128_verified
#print axioms VeilLigerito.Parameters.fastUdr128_verified
#print axioms VeilLigerito.Parameters.multi4Udr128_verified
#print axioms VeilLigerito.Parameters.slim128_verified
