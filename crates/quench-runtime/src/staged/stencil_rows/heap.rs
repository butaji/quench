//! The heap rows of a stencil: `this`, the plain and checked locals, a constant and the entry guards (identity,
//! declared, prototype, shape, stores, realm) over the stencil's places, each run as the row's own step.

use crate::staged::op_kind::KindGroup;
use super::super::object::Form;
use super::super::steps::{step_local_of, register_step_of, guard_step_of, step_value_of};
use super::super::{Constant, NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::Register;

/// Whether a step held its value: the row's proof is its `Value` outcome.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn holds<W, C>(step: Step<W, C>) -> bool {
    matches!(step, Step::Value(_))
}

/// `LoadThis` into `destination` (`step_value_of`): whether the activation holds its receiver.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_this_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_load_local_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_store_local_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_load_checked_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_store_checked_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_constant_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    word: u64,
) -> Step<S::Word, F::Control> {
    register_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LoadConst {
            destination,
            constant: Constant::untyped(crate::Value::from_bits(word)),
        },
    )
}

/// `GuardIdentity`: whether the word `source` holds exactly `expected` (`guard_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_guard_identity_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    expected: u64,
) -> bool {
    holds(guard_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardIdentity { source, expected },
    ))
}

/// `GuardDeclared`: whether the language bits of `source` meet `mask` (`guard_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_guard_declared_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    mask: u64,
) -> bool {
    holds(guard_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardDeclared { source, mask },
    ))
}

/// `GuardPrototype`: whether `source` is a direct object of `shape` with prototype `link`, (`guard_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_guard_prototype_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    shape: u64,
    link: u64,
) -> bool {
    holds(guard_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardPrototype {
            source,
            shape,
            link,
        },
    ))
}

/// `GuardShape`: whether `source` is a direct object of `shape` in storage `form`, (`guard_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_guard_shape_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: S::Word,
    shape: u64,
    form: Form,
) -> bool {
    holds(guard_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardShape {
            source,
            shape,
            form,
        },
    ))
}

/// `GuardStores`: whether the run's dispatch word `specialized` says its stores specialized (`guard_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_guard_stores_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    specialized: S::Word,
) -> bool {
    holds(guard_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardStores { specialized },
    ))
}

/// `GuardRealm`: whether the active realm's global object is `expected` (`guard_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_guard_realm_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    expected: u64,
) -> bool {
    holds(guard_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GuardRealm { expected },
    ))
}

/// A captured declaration's entry test: the depth-0 capture `slot` of the dense run of `len` values at
/// `values` holds exactly `expected` (`environment::dense_capture`); any other leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_capture_identity_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    (values, len): (S::Word, S::Word),
    slot: u16,
    expected: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let held = super::super::environment::dense_capture(stage, values, len, slot, miss)?;
    let same = stage.eq(held, expected);
    stage.guard(same, miss)
}

/// An empty allocation from the cursor run at `cursor` (`bump::bump_record`): a family with no cursor or
/// record table installed leaves at `miss`, as a spent run or a site with no template does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_empty_allocation_of<S: super::super::ArenaStage, F: super::super::stage::Family>(
    stage: &mut S,
    cursor: S::Word,
    template: super::super::bump::Template<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    let installed = stage.ne_imm(cursor, 0u64);
    stage.guard(installed, miss)?;
    let table = super::super::stage::family_base::<S, F>(stage);
    let table = stage.ne_imm(table, 0u64);
    stage.guard(table, miss)?;
    super::super::bump::bump_record::<S, F>(stage, cursor, template, miss)
}

/// `charCodeAt` of the flat string `base` names among the string records, at `index` (an int32,
/// sign-extended): its code unit where the index is in range (`code_units::code_unit`); else `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_char_code_at_of<S: super::super::Stage + crate::staged::ArenaStage<Word = u64, Cond = bool>>(
    stage: &mut S,
    base: u64,
    index: u64,
    miss: S::Miss,
) -> Option<u64> {
    let string = super::super::strings::flat_string(stage, base, miss)?;
    let within = stage.ult(index, string.length);
    stage.guard(within, miss)?;
    let wide = string.wide != 0;
    Some(super::super::code_units::code_unit(stage, wide, string.units, index))
}

/// `parseInt` in radix 10 of the flat string `base` names among the string records: the int32
/// `parse_int::decimal_int32_row` answers over its code units; any other text leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_parse_int_of<S: super::super::Stage + crate::staged::ArenaStage<Word = u64, Cond = bool>>(
    stage: &mut S,
    base: u64,
    miss: S::Miss,
) -> Option<i32> {
    let string = super::super::strings::flat_string(stage, base, miss)?;
    let wide = string.wide != 0;
    let (parsed, value) =
        super::super::parse_int::decimal_int32_row(stage, wide, string.units, string.length);
    stage.guard(parsed, miss)?;
    Some(value as i32)
}
