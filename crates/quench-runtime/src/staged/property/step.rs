//! The property operations as staged rows: each operation's admission under its kind, then the
//! word its plan or its frame produces. The stores go through `property_write`.

use crate::staged::CallKind;
use super::super::{
    NamedStore, NumericFrame, NumericStage, Operation, Step, callout, op_kind, property_write,
};
use super::Owner;
use super::read::get_field;
use crate::bytecode::Register;
use super::ArenaStage;
use op_kind::{admitted, kind_types::*};

/// The property operations of `step`: the word each produces, or `Unresolved` where the
/// frame holds no plan or callout for it.
#[inline(always)]
pub(in crate::staged) fn property_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let word = match operation {
        Operation::GetField { .. } => {
            return get_step::<KIND, S, F>(stage, frame, operation, miss);
        }
        Operation::SetField { .. } => set_step::<KIND, S, F>(stage, frame, operation, miss),
        Operation::StoreField { .. } => store_step::<KIND, S, F>(stage, frame, operation, miss),
        Operation::FieldGetHost { .. } => {
            host_get_step::<KIND, S, F>(stage, frame, operation, miss)
        }
        Operation::FieldAdd { .. } => add_step::<KIND, S, F>(stage, frame, operation, miss),
        Operation::IndexGetHost { .. } => index_step::<KIND, S, F>(stage, frame, operation, miss),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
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
        Operation::Suspend { .. } | Operation::Nop { .. } | Operation::SetField { .. } |
        Operation::FieldAdd { .. } | Operation::Delete { .. } | Operation::Call { .. } |
        Operation::SpreadCall { .. } | Operation::SuperCall { .. } | Operation::Return { .. } |
        Operation::Throw { .. } | Operation::ElementRead { .. } |
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
        Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
        Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
        Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
        Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => outside_step::<KIND, S>(),
    };
    word.map_or(Step::Unresolved, Step::Value)
}

/// The stores and host operations of `property_step_of`, the word each produces.
#[inline(always)]
fn write_or_host_word<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<S::Word> {
    if let Some(fields) = admitted::<KIND, StoreField_, _, _>(operation) {
        return store_step(stage, frame, fields, miss);
    }
    if let Some(fields) = admitted::<KIND, FieldGetHost_, _, _>(operation) {
        return host_get_step(stage, frame, fields, miss);
    }
    if let Some(fields) = admitted::<KIND, FieldAdd_, _, _>(operation) {
        return add_step(stage, frame, fields, miss);
    }
    let fields = admitted::<KIND, IndexGetHost_, _, _>(operation)?;
    index_step(stage, frame, fields, miss)
}

/// `GetField`: the read through the site's plan; where the plan leaves, the VM's named read.
#[inline(always)]
fn get_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: GetFieldFields,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    if const { op_kind::admits(KIND, &[op_kind::GET_FIELD]) } {
        let Operation::GetField {
            base,
            lookup,
            destination,
        } = operation
        else {
            unreachable!()
        };
        match get_field(stage, frame, base, lookup, miss) {
            Some(word) => Step::Value(word),
            None if frame.general_loads() => {
                stage.heap_read();
                stage.call(CallKind::Guest);
                let answer = frame.field_load(stage, lookup, destination);
                callout::defining(stage, frame, answer, Some(destination))
            }
            None => Step::Unresolved,
        }
        None => Step::Unresolved,
    }
}

/// `SetField`: the store in place by the site's plan; where the plan leaves, the VM's named
/// store. A store to `this` has no base register: the VM takes `this` where the frame holds it
/// (`Frame::this_value`).
#[inline(always)]
fn set_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: SetFieldFields,
    miss: S::Miss,
) -> Option<S::Word> {
    let SetFieldFields {
        value,
        base,
        atom,
        site,
        strict,
    } = fields;
    match property_write::set_field(stage, frame, (value, base), (atom, site), miss) {
        Some(word) => Some(word),
        None if base.is_some() => {
            store_callout(stage, frame, base, (value, atom, site, strict))
        }
        None => frame
            .this_value(stage)
            .and_then(|_| store_callout(stage, frame, base, (value, atom, site, strict))),
    }
}

/// The VM's named store of `value` to `atom` on `object` (`None` for `this`) through `site`.
#[inline(always)]
fn store_callout<S: NumericStage + ArenaStage + ArenaStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: Option<Register>,
    (value, atom, site, strict): (Register, u32, u16, bool),
) -> Option<S::Word> {
    if !frame.general_stores() {
        return None;
    }
    stage.heap_write();
    stage.call(CallKind::Guest);
    frame.field_store(
        stage,
        NamedStore {
            object,
            value,
            atom,
            site,
            strict,
        },
    )
}

/// `StoreField`: a store of a word no register names, through the site's plan.
#[inline(always)]
fn store_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: StoreFieldFields<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    let StoreFieldFields {
        base,
        value,
        fact,
        atom,
        site,
    } = fields;
    property_write::store_word(stage, frame, base, (value, fact), (atom, site), miss)
}

/// `FieldGetHost`: the VM's read of an object no register names.
#[inline(always)]
fn host_get_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: FieldGetHostFields<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::FIELD_GET_HOST]) } {
        let Operation::FieldGetHost { object, atom, site } = operation else {
            unreachable!()
        };
        stage.heap_read();
        stage.call(CallKind::Guest);
        frame.field_probe(stage, Owner::Temporary, object, atom, site, miss)
    } else {
        unreachable!()
    }
}

/// `FieldAdd`: the VM's adding store, which produces the stored value.
#[inline(always)]
fn add_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: FieldAddFields<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    let FieldAddFields {
        object,
        atom,
        site,
        value,
    } = fields;
    frame
        .field_add(stage, object, atom, site, value, miss)
        .map(|()| value)
}

/// `IndexGetHost`: the VM's keyed read where no dense element read answers it.
#[inline(always)]
fn index_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: IndexGetHostFields<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::INDEX_GET_HOST]) } {
        let Operation::IndexGetHost { base, key } = operation else {
            unreachable!()
        };
        stage.heap_read();
        stage.call(CallKind::Guest);
        frame.index_get_host(stage, base, key, miss)
    } else {
        unreachable!()
    }
}

/// The kinds of the named property operations (`property_step_of`).
kind_group!(PropertyKinds_ = op_kind::kind_types::GetField_, op_kind::kind_types::SetField_, op_kind::kind_types::StoreField_, op_kind::kind_types::FieldGetHost_, op_kind::kind_types::FieldAdd_, op_kind::kind_types::IndexGetHost_);
