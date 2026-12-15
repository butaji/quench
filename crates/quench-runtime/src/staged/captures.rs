//! Capture access as staged rows: a read of the capture `slot`, `depth` scopes out, and a store
//! to it. The frame owns where captures live (the running function's dense slots, the
//! environment chain the VM walks); the row owns the order of effects, so a store reads its
//! source once and a read defines its destination once. A binding the frame's own access does
//! not take (an uninitialized `let`, a `const`, a shared slot) is the interpreter's exact path.

use crate::staged::op_kind::{KindGroup, kind_group};
use super::{NumericFrame, NumericStage, Operation, Register, Step};

/// Run the capture row `operation`: its word, or `Unresolved` where the frame's access declines.
#[inline(always)]
kind_group!(CaptureKinds_ = super::op_kind::kind_types::LoadCapture_, super::op_kind::kind_types::StoreCapture_);

pub(super) fn step_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadCapture {
            destination,
            depth,
            slot,
            root,
        } => load_capture_of::<KIND, S, F>(stage, frame, destination, depth, slot, root),
        Operation::StoreCapture {
            source,
            depth,
            slot,
        } => store_capture_of::<KIND, S, F>(stage, frame, source, depth, slot),
        Operation::Move { .. } |
        Operation::LoadConst { .. } |
        Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } |
        Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } |
        Operation::InitializeLocal { .. } |
        Operation::Jump { .. } |
        Operation::JumpIf { .. } |
        Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } |
        Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } |
        Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } |
        Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } |
        Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } |
        Operation::AddSite { .. } |
        Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } |
        Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } |
        Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } |
        Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } |
        Operation::DefineElement { .. } |
        Operation::Safepoint { .. } |
        Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } |
        Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } |
        Operation::GuardShape { .. } |
        Operation::GuardStores { .. } |
        Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } |
        Operation::LoadName { .. } |
        Operation::Void { .. } |
        Operation::Unary { .. } |
        Operation::PropertyKey { .. } |
        Operation::Equality { .. } |
        Operation::Binary { .. } |
        Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } |
        Operation::GlobalTypeof { .. } |
        Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } |
        Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } |
        Operation::Protocol { .. } |
        Operation::ForInNext { .. } |
        Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } |
        Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } |
        Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } |
        Operation::Nop { .. } |
        Operation::GetField { .. } |
        Operation::SetField { .. } |
        Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } |
        Operation::FieldAdd { .. } |
        Operation::Delete { .. } |
        Operation::IndexGetHost { .. } |
        Operation::Call { .. } |
        Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } |
        Operation::Return { .. } |
        Operation::Throw { .. } |
        Operation::ElementRead { .. } |
        Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } |
        Operation::ElementWrite { .. } |
        Operation::CompareJump { .. } |
        Operation::WasmFloat { .. } |
        Operation::WasmInt { .. } |
        Operation::WasmJump { .. } |
        Operation::BranchTable { .. } |
        Operation::WasmState { .. } |
        Operation::WasmAccess { .. } |
        Operation::WasmVector { .. } |
        Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => {
            if const {
                super::op_kind::outside(
                    KIND,
                    &[super::op_kind::LOAD_CAPTURE, super::op_kind::STORE_CAPTURE],
                )
            } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// The capture load of `slot`, `depth` scopes out, defining `destination`, where the frame's
/// access takes it.
#[inline(always)]
fn load_capture_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    depth: u16,
    slot: u16,
    root: bool,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_CAPTURE]) } {
        stage.heap_read();
        match frame.capture_slot(stage, depth, slot, root) {
            Some((value, fact)) => {
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            }
            None => Step::Unresolved,
        }
    } else {
        Step::Unresolved
    }
}

/// The capture store of `source` to `slot`, `depth` scopes out, where the frame's access takes it.
#[inline(always)]
fn store_capture_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    depth: u16,
    slot: u16,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits::<KIND, super::op_kind::kind_types::StoreCapture_>() } {
        let value = frame.tagged(stage, source);
        stage.heap_write();
        match frame.store_capture(stage, depth, slot, value) {
            Some(()) => Step::Value(value),
            None => Step::Unresolved,
        }
    } else {
        Step::Unresolved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use crate::staged::test_frame::{Hooks, TestFrame};
    use crate::bytecode::{Op, Operand, Register, WideInstruction};
    use crate::staged::{Concrete, Edge};

    /// A frame of three registers over a function's capture slots, as the interpreter's access sees
    /// them: an uninitialized slot (`Value::DELETED`, a marker) takes neither a read nor a store.
    fn frame(slots: &[Value]) -> TestFrame<'static> {
        TestFrame::with(
            vec![0; 3],
            Hooks {
                slots: slots.iter().map(|value| value.to_bits()).collect(),
                ..Default::default()
            },
        )
    }

    fn run(frame: &mut TestFrame<'_>, operation: Operation<u64, ()>) -> Step<u64, Edge> {
        crate::staged::step(&mut Concrete::new(core::ptr::null()), frame, operation)
    }

    /// The row reads what the slots hold, through the frame's access, and a slot the access
    /// declines (a marker, past the run, a deeper scope) defines nothing.
    #[test]
    fn a_capture_read_defines_its_register_from_the_slot_or_declines() {
        let slots = [Value::number(2.5), Value::DELETED, Value::UNDEFINED];
        for (depth, slot) in [(0, 0), (0, 1), (0, 2), (0, 3), (1, 0)] {
            let mut capture = frame(&slots);
            let probe = (depth == 0)
                .then(|| slots.get(usize::from(slot)).copied())
                .flatten()
                .filter(|value| !value.is_internal_marker());
            let step = run(
                &mut capture,
                Operation::LoadCapture {
                    destination: 1,
                    depth,
                    slot,
                    root: false,
                },
            );
            match (step, probe) {
                (Step::Value(word), Some(expected)) => {
                    assert_eq!(word, expected.to_bits(), "slot {slot} depth {depth}");
                    assert_eq!(capture.registers[1], word);
                }
                (Step::Unresolved, None) => {
                    assert_eq!(capture.registers[1], 0, "a declined read defines nothing")
                }
                _ => panic!("slot {slot} depth {depth} disagrees with the probe"),
            }
        }
    }

    /// A root read is the frame's to answer: a frame with no projected binding declines it, and
    /// the same slot read as a function's own capture defines its register.
    #[test]
    fn a_root_capture_read_asks_the_frame_for_the_root_binding() {
        let mut capture = frame(&[Value::number(2.5)]);
        let read = |root| Operation::LoadCapture {
            destination: 1,
            depth: 0,
            slot: 0,
            root,
        };
        assert!(matches!(run(&mut capture, read(true)), Step::Unresolved));
        assert_eq!(
            capture.registers[1], 0,
            "a declined root read defines nothing"
        );
        assert!(
            matches!(run(&mut capture, read(false)), Step::Value(word) if word == Value::number(2.5).to_bits())
        );
    }

    #[test]
    fn a_capture_store_writes_the_source_once_or_declines() {
        let mut capture = frame(&[Value::UNDEFINED, Value::DELETED]);
        capture.registers[0] = Value::number(7.0).to_bits();
        assert!(
            matches!(run(&mut capture, Operation::StoreCapture { source: 0, depth: 0, slot: 0 }),
            Step::Value(word) if word == Value::number(7.0).to_bits())
        );
        assert_eq!(capture.hooks.slots[0], Value::number(7.0).to_bits());
        assert!(matches!(
            run(
                &mut capture,
                Operation::StoreCapture {
                    source: 0,
                    depth: 0,
                    slot: 1
                }
            ),
            Step::Unresolved
        ));
        assert_eq!(
            capture.hooks.slots[1],
            Value::DELETED.to_bits(),
            "an uninitialized binding keeps its marker"
        );
    }

    /// `LoadCapture` and `StoreCapture` decode to the rows, a returning read to none.
    #[test]
    fn the_capture_opcodes_decode_to_their_rows() {
        let imm = crate::bytecode::ImmediateLayout::capture_immediate(1, 4);
        let load = Operation::<u64, ()>::decode(
            WideInstruction::new(Op::LoadCapture, 2, 0, 0, imm),
            crate::staged::DecodeContext::EMPTY,
        );
        assert!(load.and_then(Operation::as_load_capture).is_some_and(|l| {
            l.destination == Register::from_raw(2) && l.depth == 1 && l.slot == 4 && !l.root
        }));
        let store = Operation::<u64, ()>::decode(
            WideInstruction::new(Op::StoreCapture, 3, 0, 0, imm),
            crate::staged::DecodeContext::EMPTY,
        );
        assert!(store.and_then(Operation::as_store_capture).is_some_and(|s| {
            s.source == Register::from_raw(3) && s.depth == 1 && s.slot == 4
        }));
        let returning = WideInstruction::new(
            Op::LoadCapture,
            2 | crate::bytecode::RETURN_REGISTER,
            0,
            0,
            imm,
        );
        assert!(
            Operation::<u64, ()>::decode(returning, crate::staged::DecodeContext::EMPTY).is_none()
        );
    }
}
