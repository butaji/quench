//! The array and typed-array operations of a staged frame's heap: the direct array check, the
//! lengths and the append, each answered by the frame.

use super::*;

/// The array and typed-array operations over a frame's heap: each answer is the frame's
/// (`Frame::direct_array`, `array_length`, `typed_length`, `array_append`), and the default leaves
/// the row to the VM.
#[inline(always)]
pub(super) fn array_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        direct @ Operation::DirectArray { .. } => {
            direct_array_step_of::<KIND, _, _>(stage, frame, direct)
        }
        length @ Operation::ArrayLength { .. } => {
            array_length_step_of::<KIND, _, _>(stage, frame, length)
        }
        length @ Operation::TypedLength { .. } => {
            typed_length_step_of::<KIND, _, _>(stage, frame, length)
        }
        append @ Operation::ArrayAppend { .. } => {
            array_append_step_of::<KIND, _, _>(stage, frame, append)
        }
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::LoadName { .. } | Operation::Void { .. } |
        Operation::Unary { .. } | Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::Binary { .. } | Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } | Operation::CloneEnv { .. } |
        Operation::GlobalTypeof { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::Nop { .. } | Operation::GetField { .. } |
        Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => unreachable!(),
    }
}

/// The direct array check: the frame's answer is the constant zero word.
#[inline(always)]
fn direct_array_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::DirectArray { source } = operation else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::DIRECT_ARRAY]) } {
        stage.heap_read();
        match frame.direct_array(stage, source) {
            Some(()) => Step::Value(stage.constant(0)),
            None => Step::Unresolved,
        }
    } else {
        unreachable!()
    }
}

/// An array length: the frame's length word is written to the destination.
#[inline(always)]
fn array_length_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::ArrayLength {
        destination,
        source,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::ARRAY_LENGTH]) } {
        stage.heap_read();
        match frame.array_length(stage, source) {
            Some((value, fact)) => {
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            }
            None => Step::Unresolved,
        }
    } else {
        unreachable!()
    }
}

/// A typed array's length: the frame's length word is written to the destination.
#[inline(always)]
fn typed_length_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::TypedLength {
        destination,
        source,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::TYPED_LENGTH]) } {
        stage.heap_read();
        match frame.typed_length(stage, source) {
            Some((value, fact)) => {
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            }
            None => Step::Unresolved,
        }
    } else {
        unreachable!()
    }
}

/// An array append: the appended word is the value the append defines.
#[inline(always)]
fn array_append_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::ArrayAppend { array, value } = operation else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::ARRAY_APPEND]) } {
        let word = frame.tagged(stage, value);
        // The append writes the backing; the VM's fallback grows it, which allocates storage.
        stage.heap_read();
        stage.heap_write();
        stage.allocate(AllocKind::Storage);
        defined_step(word, frame.array_append(stage, array, word))
    } else {
        unreachable!()
    }
}
