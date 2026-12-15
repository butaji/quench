//! The property-add, naming and `instanceof` operations of a staged frame, each over the frame's
//! miss edge or its operand words.

use super::*;

/// The property-add and naming sites over the frame's miss edge: a hit defines the written word, a
/// decline leaves the record to the VM (`add::site_add`, `naming::site_name`).
#[inline(always)]
pub(super) fn site_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        add @ Operation::AddSite { .. } => add_site_step_of::<KIND, _, _>(stage, frame, add),
        naming @ Operation::NamingSite { .. } => {
            naming_site_step_of::<KIND, _, _>(stage, frame, naming)
        }
        instance @ Operation::InstanceOf { .. } => {
            instance_of_step_of::<KIND, _, _>(stage, frame, instance)
        }
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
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

/// A property-add site: the written value is the word the add defines.
#[inline(always)]
fn add_site_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::AddSite {
        records,
        object,
        edge,
        link,
        form,
        value,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::ADD_SITE]) } {
        let done = add::site_add(
            stage,
            records,
            object,
            (edge, link),
            form,
            value,
            frame.miss(),
        );
        defined_step(value, done)
    } else {
        unreachable!()
    }
}

/// A naming site: the defined word is the name.
#[inline(always)]
fn naming_site_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::NamingSite {
        records,
        function,
        naming,
        form,
        name,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::NAMING_SITE]) } {
        let done = naming::site_name(stage, records, function, naming, form, name, frame.miss());
        defined_step(name, done)
    } else {
        unreachable!()
    }
}

/// `instanceof` over the frame's constructor check: the boolean it decides is written to the
/// destination, and a frame that cannot decide leaves the row.
#[inline(always)]
fn instance_of_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::InstanceOf {
        destination,
        value,
        constructor,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::INSTANCE_OF]) } {
        let (value, constructor) = (frame.tagged(stage, value), frame.tagged(stage, constructor));
        // The chain walk reads the heap, and the VM's fallback runs `Symbol.hasInstance`, which is guest code.
        stage.heap_read();
        stage.call(CallKind::Guest);
        let Some(holds) = frame.instance_of(stage, value, constructor) else {
            return Step::Unresolved;
        };
        let (boolean, fact) = frame.boolean(stage, holds);
        frame.write(stage, destination, boolean, fact);
        Step::Value(boolean)
    } else {
        unreachable!()
    }
}
