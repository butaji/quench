//! The staged heap operations: literal allocation, the host helpers and the dense element
//! write, each over the frame's proof.

use super::*;
use crate::staged::op_kind::KindGroup;
use op_kind::{split_admitted, admitted, kind_types::*};

#[path = "heap/arrays.rs"]
pub(super) mod arrays;
#[path = "heap/sites.rs"]
mod sites;

use arrays::array_step_of;
use sites::site_step_of;

/// The heap operations: literal allocation, the host helpers and element access. A frame with
/// no heap for the operation leaves it `Unresolved` for its host path.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn heap_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        allocate @ Operation::Allocate { .. } => {
            allocation_step_of::<KIND, _, _>(stage, frame, allocate)
        }
        define @ Operation::DefineElement { .. } => {
            element_define_step_of::<KIND, _, _>(stage, frame, define)
        }
        helper @ (Operation::IndexSetHelper { .. } | Operation::FieldStoreMiss { .. }) => {
            helper_step_of::<KIND, _, _>(stage, frame, helper)
        }
        site @ (Operation::AddSite { .. }
        | Operation::InstanceOf { .. }) => site_step_of::<KIND, _, _>(stage, frame, site),
        array @ (Operation::DirectArray { .. }
        | Operation::ArrayLength { .. }
        | Operation::TypedLength { .. }
        | Operation::ArrayAppend { .. }) => array_step_of::<KIND, _, _>(stage, frame, array),
        index => index_step_of::<KIND, _, _>(stage, frame, index),
    }
}

/// The step of an operation whose frame answer defined `word`; a declined answer leaves the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn defined_step<W, C>(word: W, done: Option<()>) -> Step<W, C> {
    match done {
        Some(()) => Step::Value(word),
        None => Step::Unresolved,
    }
}

/// An allocation row over a frame's heap.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn allocation_step_of<KIND: KindGroup, S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match admitted::<KIND, Allocate_, _, _>(operation) {
        Some(fields) => allocation_row(stage, frame, fields),
        None => Step::Unresolved,
    }
}

/// Run a decoded allocation, consuming its proof once.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn allocation_row<S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: AllocateFields<S::Proof>,
) -> Step<S::Word, F::Control> {
    let AllocateFields { destination, allocation, proof } = fields;
    stage.allocate(AllocKind::Record);
    match frame.allocate_value(stage, destination, allocation, proof) {
        Some(value) => Step::Value(value),
        None => Step::Unresolved,
    }
}

/// `allocation_step_of` for any operation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn allocation_step<S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    allocation_step_of::<op_kind::Any_, S, F>(stage, frame, operation)
}

/// An array literal's element definition over a frame's definer (`AllocationFrame::define_element`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn element_define_step_of<KIND: KindGroup, S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Some(DefineElementFields {
        array,
        index,
        value,
    }) = admitted::<KIND, DefineElement_, _, _>(operation)
    else {
        return Step::Unresolved;
    };
    let array = frame.tagged(stage, array);
    let value = frame.tagged(stage, value);
    defined_step(value, frame.define_element(stage, array, index, value))
}

/// `element_define_step_of` for any operation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn element_define_step<S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    element_define_step_of::<op_kind::Any_, S, F>(stage, frame, operation)
}

/// A host helper callout (the element store's helper) over the frame's proof.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn helper_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let operation = match split_admitted::<KIND, IndexSetHelper_, _, _>(operation) {
        Ok(fields) => return index_set_helper_step(stage, frame, fields),
        Err(operation) => operation,
    };
    match admitted::<KIND, FieldStoreMiss_, _, _>(operation) {
        Some(fields) => field_store_miss_step(stage, frame, fields),
        None => Step::Unresolved,
    }
}

/// The element store's index-set helper: the stored value is the word it defines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn index_set_helper_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: IndexSetHelperFields<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let IndexSetHelperFields {
        base,
        key,
        value,
        proof,
    } = fields;
    stage.call(CallKind::Helper);
    defined_step(
        value,
        frame.index_set_helper(stage, base, key, value, proof),
    )
}

/// A field store that missed its shape: the stored value is the word it defines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn field_store_miss_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: FieldStoreMissFields<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let FieldStoreMissFields {
        object,
        atom,
        site,
        value,
        proof,
    } = fields;
    stage.call(CallKind::Helper);
    defined_step(
        value,
        frame.field_store_miss(stage, object, atom, site, value, proof),
    )
}

/// A dense element write over a frame's view proof.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn index_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match admitted::<KIND, IndexWrite_, _, _>(operation) {
        Some(IndexWriteFields {
            index,
            value,
            proof,
        }) => defined_step(value, frame.index_write(stage, index, value, proof)),
        None => Step::Unresolved,
    }
}
