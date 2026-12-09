module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-! ## Approval-kernel specification

Anneal's `spec-preflight` requires specification modules to be independent of
`Anneal.*` proof libraries.  This module therefore states only the boundary the
current proof discharges:

* `safety` is the caller's UB obligation.  `read_only_allowed_code` is safe Rust, so the
  captured body is checked for fault-freedom/termination without a caller
  precondition.
* `property` is deliberately `True`: this first Anneal lane is a **safety and
  termination** verification of the read-only guard, not a postcondition
  proof.  The functional protocol contract is checked by the TLA+
  `ApprovalGate` model, and the policy table is exhaustively cross-checked
  against the Rust kernel by `kernel_matches_the_original_policy_matrix` in
  `dshr-agent`.

Raising the property to a real postcondition is the next proof milestone; it
must not be silently weakened or waived.
-/

/-- The only property this lane claims is that the selected guard executes
without faults and terminates for every valid input. -/
noncomputable def specs : Specs :=
  {
    safety := fun _ _ => True
    property := fun _ => True
  }

end Spec

end
