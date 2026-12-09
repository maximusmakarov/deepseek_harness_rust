module
prelude
public import Expected
import Anneal.MirWp.Execution
import Anneal.LoopInv

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Anneal.LoopInv

private theorem write_i8 (ls : List LocalSlot) (idx : LocalId)
    (bits : BitVec 128) (hTrunc : truncateBits .i8 bits = bits)
    (old : Option Val) (ls' : List LocalSlot)
    (hOld : Trusted.MirSemantics.getElem? ls idx = some (.immediate old))
    (hSet : setElem? ls idx (.immediate (some (.scalar ⟨.i8, false, bits⟩))) =
      some ls') :
    writePlace ls entryMemory idx (.int .i8 false)
        (.scalar ⟨.i8, false, bits⟩) =
      .ok (ls', entryMemory) := by
  have hCheck : checkVal (.scalar ⟨.i8, false, bits⟩) (.int .i8 false) = true :=
    checkVal_int_iff.mpr ⟨bits, rfl, hTrunc⟩
  unfold writePlace
  rw [ite_bool_false (by rw [hCheck]; rfl), hOld, hSet]

private theorem write_bool (ls : List LocalSlot) (idx : LocalId) (b : Bool)
    (old : Option Val) (ls' : List LocalSlot)
    (hOld : Trusted.MirSemantics.getElem? ls idx = some (.immediate old))
    (hSet : setElem? ls idx (.immediate (some (.bool b))) = some ls') :
    writePlace ls entryMemory idx .bool (.bool b) =
      .ok (ls', entryMemory) := by
  have hCheck : checkVal (.bool b) .bool = true :=
    checkVal_bool_iff.mpr ⟨b, rfl⟩
  unfold writePlace
  rw [ite_bool_false (by rw [hCheck]; rfl), hOld, hSet]

private theorem evalPrimitiveOperand_move
    (tys : List MirTy) (locals : List LocalSlot) (mem : MemoryState)
    (idx : LocalId) (ty : MirTy) (val : Val) (locals' : List LocalSlot)
    (hTy : Trusted.MirSemantics.getElem? tys idx = some ty)
    (hLoc : Trusted.MirSemantics.getElem? locals idx =
      some (.immediate (some val)))
    (hSet : setElem? locals idx (liveUninitSlot ty) = some locals')
    (hPrim : isPrimitiveReadableTy ty = true) :
    evalPrimitiveOperand tys locals mem (.move (Place.mk idx [])) =
      .ok (val, locals', mem) := by
  unfold evalPrimitiveOperand evalOperandToSlot
  dsimp only
  rw [hTy, hLoc]
  simp [hSet, hPrim]

private theorem evalPrimitiveOperand_const
    (tys : List MirTy) (locals : List LocalSlot) (mem : MemoryState)
    (ty : MirTy) (lit : ConstLit) (val : Val)
    (h : evalConstLit ty lit = .ok val)
    (hPrim : isPrimitiveReadableTy ty = true) :
    evalPrimitiveOperand tys locals mem
        (.constant (ConstOperand.mk ty lit)) =
      .ok (val, locals, mem) := by
  unfold evalPrimitiveOperand evalOperandToSlot
  dsimp only
  rw [h]
  simp [hPrim]

/-- One-frame `evalStep`: with the body, block and statement selected by
concrete `getElem?` facts, the step is exactly `evalStatement`.  This bridges
the `match activeFrameBody … / match getElem? …` wrapper that does not reduce
under a symbolic frame. -/
private theorem evalStep_of_single_frame
    (body : Body) (frame : FrameState) (mem : MemoryState) (cm : CallerMemory)
    (stmt : StatementKind) (res : StepResult State TerminalOut)
    (hActive : activeFrameBody (bodyProg body) frame = some body)
    (hBlock : ∃ bb : BasicBlock,
      Trusted.MirSemantics.getElem? body.basicBlocks frame.blockIdx = some bb ∧
      Trusted.MirSemantics.getElem? bb.statements frame.stmtIdx = some stmt)
    (hEval : evalStatement body frame mem cm stmt = res) :
    evalStep (bodyProg body) 0
      ({ frames := [frame], callerMem := cm, mem := mem } : State) = res := by
  let ⟨bb, hb, hs⟩ := hBlock
  unfold evalStep
  dsimp only
  rw [hActive]
  simp only [hb, hs]
  exact hEval

private theorem executes_guard (bits : BitVec 128)
    (hTrunc : truncateBits .i8 bits = bits) :
    Executes Captured.body_0
      (mkState 0 0 (initLocalsLoop Captured.body_0
        [.scalar ⟨.i8, false, bits⟩] 0 Captured.body_0.locals))
      (.bool (decide (decodeScalar ⟨.i8, false, bits⟩ ≤ 5))) := by
  let v : Val := .scalar ⟨.i8, false, bits⟩
  let b : Bool := decide (decodeScalar ⟨.i8, false, bits⟩ ≤ 5)
  have hInit :
      initLocalsLoop Captured.body_0 [v] 0 Captured.body_0.locals =
      [.immediate none, .immediate (some v), .dead] := rfl
  rw [hInit]
  have hStep0 :
      evalStep (bodyProg Captured.body_0) 0
        (mkState 0 0 [.immediate none, .immediate (some v), .dead]) =
      .step (mkState 0 1 [.immediate none, .immediate (some v), .immediate none]) := by
    rfl
  have hWrite1 :
      writePlace [.immediate none, .immediate (some v), .immediate none]
        entryMemory 2 (.int .i8 false) v =
      .ok ([.immediate none, .immediate (some v), .immediate (some v)],
           entryMemory) := by
    exact write_i8 _ _ bits hTrunc none _ rfl rfl
  have hStep1 :
      evalStep (bodyProg Captured.body_0) 0
        (mkState 0 1 [.immediate none, .immediate (some v), .immediate none]) =
      .step (mkState 0 2
        [.immediate none, .immediate (some v), .immediate (some v)]) := by
    change
      (match writePlace [.immediate none, .immediate (some v), .immediate none]
          entryMemory 2 (.int .i8 false) v with
       | .error k => StepResult.fault k
       | .ok (ls, mem) =>
         StepResult.step
           ({ frames := [{ defId := 0, blockIdx := 0, stmtIdx := 2, locals := ls }]
              callerMem := ⟨[]⟩
              mem := mem } : State)) = _
    rw [hWrite1]
    rfl
  have hMove :
      evalPrimitiveOperand Captured.body_0.locals
        [.immediate none, .immediate (some v), .immediate (some v)] entryMemory
        (.move (Place.mk 2 [])) =
      .ok (v, [.immediate none, .immediate (some v), .immediate none],
           entryMemory) := by
    exact evalPrimitiveOperand_move _ _ _ 2 (.int .i8 false) v _ rfl rfl rfl rfl
  have hConst :
      evalPrimitiveOperand Captured.body_0.locals
        [.immediate none, .immediate (some v), .immediate none] entryMemory
        (.constant (ConstOperand.mk (.int .i8 false)
          (ConstLit.scalar (BitVec.ofNat 128 5)))) =
      .ok (.scalar ⟨.i8, false, BitVec.ofNat 128 5⟩,
           [.immediate none, .immediate (some v), .immediate none],
           entryMemory) := by
    exact evalPrimitiveOperand_const _ _ _ (.int .i8 false)
      (ConstLit.scalar (BitVec.ofNat 128 5)) _ rfl rfl
  have hWrite2 :
      writePlace [.immediate none, .immediate (some v), .immediate none]
        entryMemory 0 .bool (.bool b) =
      .ok ([.immediate (some (.bool b)), .immediate (some v),
            .immediate none], entryMemory) := by
    exact write_bool _ _ b none _ rfl rfl
  have hStatement :
      evalStatement Captured.body_0
        { defId := 0, blockIdx := 0, stmtIdx := 2,
          locals := [.immediate none, .immediate (some v), .immediate (some v)] }
        entryMemory ⟨[]⟩
        (.assign (Place.mk 0 [])
          (.binaryOp .le (Operand.move (Place.mk 2 []))
            (Operand.constant (ConstOperand.mk (.int .i8 false)
              (ConstLit.scalar (BitVec.ofNat 128 5)))))) =
      .step
        { frames := [{ defId := 0, blockIdx := 0, stmtIdx := 3,
                       locals := [.immediate (some (.bool b)),
                                  .immediate (some v), .immediate none] }]
          callerMem := ⟨[]⟩
          mem := entryMemory } := by
    apply evalStatement_assign_binaryOp
      (dstTy := .bool) (val := .bool b)
      (ls := [.immediate none, .immediate (some v), .immediate none])
      (ls' := [.immediate (some (.bool b)), .immediate (some v),
               .immediate none])
      (m₁ := entryMemory) (m₂ := entryMemory)
    · rfl
    · rfl
    · exact evalRvalue_binaryOp
        (lVal := v) (rVal := .scalar ⟨.i8, false, BitVec.ofNat 128 5⟩)
        (res := .bool b)
        (ls₁ := [.immediate none, .immediate (some v), .immediate none])
        (ls₂ := [.immediate none, .immediate (some v), .immediate none])
        (m₁ := entryMemory) (m₂ := entryMemory) hMove hConst rfl
    · exact hWrite2
  have hStep2 :
      evalStep (bodyProg Captured.body_0) 0
        (mkState 0 2 [.immediate none, .immediate (some v), .immediate (some v)]) =
      .step (mkState 0 3
        [.immediate (some (.bool b)), .immediate (some v), .immediate none]) := by
    rw [show mkState 0 2
          [.immediate none, .immediate (some v), .immediate (some v)] =
        ({ frames := [{ defId := 0, blockIdx := 0, stmtIdx := 2,
                        locals := [.immediate none, .immediate (some v),
                                   .immediate (some v)] }],
           callerMem := ⟨[]⟩, mem := entryMemory } : State) from rfl]
    exact evalStep_of_single_frame Captured.body_0 _ entryMemory ⟨[]⟩
      (StatementKind.assign (Place.mk 0 [])
        (.binaryOp .le (Operand.move (Place.mk 2 []))
          (Operand.constant (ConstOperand.mk (.int .i8 false)
            (ConstLit.scalar (BitVec.ofNat 128 5))))))
      _ rfl ⟨_, rfl, rfl⟩ hStatement
  have hStep3 :
      evalStep (bodyProg Captured.body_0) 0
        (mkState 0 3
          [.immediate (some (.bool b)), .immediate (some v), .immediate none]) =
      .step (mkState 0 4
        [.immediate (some (.bool b)), .immediate (some v), .dead]) := by
    rfl
  have hStep4 :
      evalStep (bodyProg Captured.body_0) 0
        (mkState 0 4
          [.immediate (some (.bool b)), .immediate (some v), .dead]) =
      .done (.returned ⟨.bool b, ⟨[]⟩⟩) := by
    rfl
  exact .next hStep0 (.next hStep1 (.next hStep2 (.next hStep3 (.ret hStep4))))

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ?_⟩
  · intro id body found
    cases id with
    | zero =>
      injection found with hEq
      subst hEq
      refine bodyVerified_of_safe rfl rfl (fun args valid _ => ?_)
      unfold ValidEntryArgs at valid
      change checkArgsMatch args [.int .i8 false] = true at valid
      rw [checkArgsMatch_cons_iff] at valid
      let ⟨v, rest, hCons, hv, hNil⟩ := valid
      rw [checkArgsMatch_nil_iff] at hNil
      subst hCons
      subst hNil
      rw [checkVal_int_iff] at hv
      let ⟨bits, hvEq, hTrunc⟩ := hv
      subst hvEq
      exact executes_safe (executes_guard bits hTrunc)
    | succ id => cases found
  · refine ⟨Captured.body_0, rfl, fun bits hTrunc => ?_⟩
    exact behavior_of_returns rfl rfl
      (by
        unfold ValidEntryArgs
        change checkArgsMatch [.scalar ⟨.i8, false, bits⟩] [.int .i8 false] = true
        rw [checkArgsMatch_cons_iff]
        exact ⟨_, _, rfl, checkVal_int_iff.mpr ⟨bits, rfl, hTrunc⟩, rfl⟩)
      (executes_returns (executes_guard bits hTrunc))

end Proof
