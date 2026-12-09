module
prelude
public import Expected
import Anneal.AiPcc.MirPcc

namespace Proof

set_option maxRecDepth 100000
set_option maxHeartbeats 0

open Trusted.MirAst Trusted.MirSemantics Anneal.AiPcc

/-- `read_only_allowed_code` is acyclic and call-free, so `AutoProve` discharges
the per-body `BodyVerified` obligation in one pass. Everything else in
`ProgramVerified` is concrete metadata; the property is `True` by construction
(see `Spec.lean`). The full `decide_code` composition is covered by the
exhaustive matrix test and the TLA `ApprovalGate` model. -/
public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, True.intro⟩
  intro defId body found
  cases defId with
  | zero =>
      have same : Captured.program.bodies[0] = body := Option.some.inj found
      subst body
      exact AutoProve.bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | succ _ =>
      cases found

end Proof
