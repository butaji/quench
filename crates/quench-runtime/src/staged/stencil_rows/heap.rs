//! The heap rows of a stencil: `this`, the plain and checked locals, a constant and the entry guards (identity,
//! declared, prototype, shape, stores, live, realm) over the stencil's places, each run as the row's own step.

use super::super::object::Form;
use super::super::steps::{step_local_of, step_of, step_value_of};
use super::super::{Constant, NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::Register;

/// Whether a step held its value: the row's proof is its `Value` outcome.
#[inline(always)]
fn holds<W, C>(step: Step<W, C>) -> bool {
    matches!(step, Step::Value(_))
}

/// `LoadThis` into `destination` (`step_value_of`): whether the activation holds its receiver.
#[inline(always)]
pub(crate) fn step_this_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> bool {
    holds(step_value_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LoadThis { destination },
    ))
}

/// `LoadLocalPlain` of local slot `slot` into `destination` (`step_local_of`): whether the slot is read.
#[inline(always)]
pub(crate) fn step_load_local_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> bool {
    holds(step_local_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LoadLocalPlain { destination, slot },
    ))
}

/// `StoreLocalPlain` of `source` into local slot `slot` (`step_local_of`), with no result register: whether it is stored.
#[inline(always)]
pub(crate) fn step_store_local_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    slot: u16,
) -> bool {
    holds(step_local_of::<KIND, _, _>(
        stage,
        frame,
        Operation::StoreLocalPlain {
            source,
            slot,
            result: None,
        },
    ))
}

/// `LoadLocalChecked` of an initialized, non-numeric local `slot` into `destination` (`step_local_of`): whether it is read.
#[inline(always)]
pub(crate) fn step_load_checked_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> bool {
    holds(step_local_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LoadLocalChecked {
            destination,
            slot,
            numeric: false,
        },
    ))
}

/// `StoreLocalChecked` of `source` into an initialized local `slot` with no result (`step_local_of`): whether it is stored.
#[inline(always)]
pub(crate) fn step_store_checked_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    slot: u16,
) -> bool {
    holds(step_local_of::<KIND, _, _>(
        stage,
        frame,
        Operation::StoreLocalChecked {
            source,
            slot,
            result: None,
            initializing: false,
        },
    ))
}

/// The untyped constant `word` defined into `destination` (`LoadConst`), run as its step.
#[inline(always)]
pub(crate) fn step_constant_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    word: u64,
) -> Step<S::Word, F::Control> {
    step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LoadConst {
            destination,
            constant: Constant::untyped(crate::Value::from_bits(word)),
        },
    )
}

/// `GuardIdentity`: whether the word `source` holds exactly `expected` (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_identity_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    expected: u64,
) -> bool {
    holds(step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardIdentity { source, expected },
    ))
}

/// `GuardDeclared`: whether the language bits of `source` meet `mask` (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_declared_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    mask: u64,
) -> bool {
    holds(step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardDeclared { source, mask },
    ))
}

/// `GuardPrototype`: whether `source` is a direct object of `shape` with prototype `link`, its record in `records` (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_prototype_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    records: S::Word,
    shape: u64,
    link: u64,
) -> bool {
    holds(step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardPrototype {
            source,
            records,
            shape,
            link,
        },
    ))
}

/// `GuardShape`: whether `source` is a direct object of `shape` in storage `form`, its record in `records` (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_shape_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    records: S::Word,
    shape: u64,
    form: Form,
) -> bool {
    holds(step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardShape {
            source,
            records,
            shape,
            form,
        },
    ))
}

/// `GuardStores`: whether the run's dispatch word `specialized` says its stores specialized (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_stores_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    specialized: S::Word,
) -> bool {
    holds(step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardStores { specialized },
    ))
}

/// `GuardLive`: whether the code's invalidation word is zero (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_live_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
) -> bool {
    holds(step_of::<KIND, _, _>(stage, frame, Operation::GuardLive))
}

/// `GuardRealm`: whether the active realm's global object is `expected` (`step_of`).
#[inline(always)]
pub(crate) fn step_guard_realm_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    expected: u64,
) -> bool {
    holds(step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardRealm { expected },
    ))
}
