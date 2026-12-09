module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Functional contract of the read-only guard: for every in-range `u8` code
the captured body returns `true` exactly when the code's numeric value is at
most 5.  `decodeScalar` is the trusted scalar decoder of the MIR model, not a
branch copied from the Rust source. -/
def read_only_guard (program : Program) : Prop :=
  ∃ body, program.bodies = [body] ∧
    ∀ bits : BitVec 128,
      truncateBits .i8 bits = bits →
      Behavior (entryProgForBody program 0)
        { args := [.scalar ⟨.i8, false, bits⟩] }
        (.returned ⟨.bool (decide (decodeScalar ⟨.i8, false, bits⟩ ≤ 5)), ⟨[]⟩⟩)

noncomputable def specs : Specs :=
  { safety := fun _ _ => True
    property := read_only_guard }

end Spec
