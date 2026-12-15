//! One op of `run`: the route from an op kind to its group, and each group's arms. A group's match names
//! its own kinds and the others through `other_kinds!`, so every match stays exhaustive.

use super::*;
use crate::staged::string_layout::StringBases;
use crate::staged::{ArenaStage};

/// The op kinds a group's match does not take, as one pattern: a group's arms and this pattern cover
/// every `IcOp`, so the compiler checks each group.
macro_rules! other_kinds {
    (guards) => {
        IcOp::Prototype
            | IcOp::LoadSlot { .. }
            | IcOp::LoadPrototypeSlot(_)
            | IcOp::PrototypeConstants(_)
            | IcOp::HolderConstant(_)
            | IcOp::Held { .. }
            | IcOp::HeldString { .. }
            | IcOp::HeldNumber { .. }
            | IcOp::GetterOwn { .. }
            | IcOp::OwnConstant { .. }
            | IcOp::ArrayLength { .. }
            | IcOp::StringLength { .. }
    };
    (loads) => {
        IcOp::GuardShape(_)
            | IcOp::GuardLayout(_)
            | IcOp::GuardShapeFormed(_)
            | IcOp::GuardImageLayout(_)
            | IcOp::GuardFormed { .. }
            | IcOp::Prototype
            | IcOp::Held { .. }
            | IcOp::HeldString { .. }
            | IcOp::HeldNumber { .. }
            | IcOp::GetterOwn { .. }
            | IcOp::OwnConstant { .. }
            | IcOp::ArrayLength { .. }
            | IcOp::StringLength { .. }
    };
    (held) => {
        IcOp::GuardShape(_)
            | IcOp::GuardLayout(_)
            | IcOp::GuardShapeFormed(_)
            | IcOp::GuardImageLayout(_)
            | IcOp::GuardFormed { .. }
            | IcOp::Prototype
            | IcOp::LoadSlot { .. }
            | IcOp::LoadPrototypeSlot(_)
            | IcOp::PrototypeConstants(_)
            | IcOp::HolderConstant(_)
            | IcOp::OwnConstant { .. }
            | IcOp::ArrayLength { .. }
            | IcOp::StringLength { .. }
    };
    (own) => {
        IcOp::GuardShape(_)
            | IcOp::GuardLayout(_)
            | IcOp::GuardShapeFormed(_)
            | IcOp::GuardImageLayout(_)
            | IcOp::GuardFormed { .. }
            | IcOp::Prototype
            | IcOp::LoadSlot { .. }
            | IcOp::LoadPrototypeSlot(_)
            | IcOp::PrototypeConstants(_)
            | IcOp::HolderConstant(_)
            | IcOp::Held { .. }
            | IcOp::HeldString { .. }
            | IcOp::HeldNumber { .. }
            | IcOp::GetterOwn { .. }
    };
}

/// One op of `run` over the record `at` reached: `Continue` to the next op, or `Break` with the read
/// (`None` where a guard left at `miss`).
#[inline(always)]
pub(super) fn run_op<S: ArenaStage>(
    stage: &mut S,
    op: &IcOp<'_>,
    at: &mut Reached<S::Word, S::Cond>,
    records: Option<S::Word>,
    miss: S::Miss,
) -> core::ops::ControlFlow<Option<S::Word>> {
    match *op {
        IcOp::GuardShape(_)
        | IcOp::GuardLayout(_)
        | IcOp::GuardShapeFormed(_)
        | IcOp::GuardImageLayout(_)
        | IcOp::GuardFormed { .. } => run_guard_op(stage, op, at, miss),
        IcOp::Prototype => step_prototype(stage, at, records, miss),
        IcOp::LoadSlot { .. }
        | IcOp::LoadPrototypeSlot(_)
        | IcOp::PrototypeConstants(_)
        | IcOp::HolderConstant(_) => run_load_op(stage, op, at, miss),
        IcOp::Held { .. }
        | IcOp::HeldString { .. }
        | IcOp::HeldNumber { .. }
        | IcOp::GetterOwn { .. } => run_held_op(stage, op, at.record, miss),
        IcOp::OwnConstant { .. } | IcOp::ArrayLength { .. } | IcOp::StringLength { .. } => {
            run_own_op(stage, op, at.record, miss)
        }
    }
}

/// The read moves to the record's prototype (`Prototype`), an object record, else it leaves at `miss`.
/// Out of line only in an unoptimized build (`cfg(quench_unoptimized)`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
fn step_prototype<S: ArenaStage>(
    stage: &mut S,
    at: &mut Reached<S::Word, S::Cond>,
    records: Option<S::Word>,
    miss: S::Miss,
) -> core::ops::ControlFlow<Option<S::Word>> {
    let link = proto_link(stage, at.record);
    let Some(id) = proto_object_record_id(stage, link, miss) else {
        return core::ops::ControlFlow::Break(None);
    };
    let records = records.expect("a read through a prototype has the record table");
    *at = Reached::bare(object_record_at(stage, records, id));
    core::ops::ControlFlow::Continue(())
}

/// Macro `guarded` of the guard ops: the held proof, or the read left at `miss`.
macro_rules! guarded {
    ($e:expr) => {
        match $e {
            Some(held) => held,
            None => return core::ops::ControlFlow::Break(None),
        }
    };
}

/// The guard ops: each proves the record's shape or layout into `at` (`shaped`, `formed`), or leaves at `miss`.
#[inline(always)]
fn run_guard_op<S: Stage>(
    stage: &mut S,
    op: &IcOp<'_>,
    at: &mut Reached<S::Word, S::Cond>,
    miss: S::Miss,
) -> core::ops::ControlFlow<Option<S::Word>> {
    match *op {
        IcOp::GuardShape(shape) => at.shaped = Some(guarded!(guard_shape(stage, at, shape, miss))),
        IcOp::GuardLayout(id) => {
            at.shaped = Some(guarded!(guard_layout(stage, at, id, miss)));
            at.formed = Some(layout_form(id));
        }
        IcOp::GuardShapeFormed(shape) => {
            at.shaped = Some(guarded!(guard_shape_formed(stage, at, shape, miss)));
            at.formed = Some(0);
        }
        IcOp::GuardImageLayout(key) => {
            at.shaped = Some(guarded!(guard_image_layout(stage, at, key, miss)));
            at.formed = Some(0);
        }
        IcOp::GuardFormed { id, form } => {
            at.shaped = Some(guarded!(guard_layout(stage, at, id, miss)));
            debug_assert_eq!(layout_form(id), form, "a fixed form's layout names it");
            at.formed = Some(form);
        }
        other_kinds!(guards) => unreachable!("`run_op` routes only guards here"),
    }
    core::ops::ControlFlow::Continue(())
}

/// The load ops: the value at a slot of the guarded record, or of its holder, ends the read.
#[inline(always)]
fn run_load_op<S: ArenaStage>(
    stage: &mut S,
    op: &IcOp<'_>,
    at: &mut Reached<S::Word, S::Cond>,
    miss: S::Miss,
) -> core::ops::ControlFlow<Option<S::Word>> {
    let read = match *op {
        IcOp::LoadSlot {
            slot,
            form,
            storage_len,
            rep,
        } => load_slot(stage, at, (slot, rep), form, storage_len, miss),
        IcOp::LoadPrototypeSlot(slot) => prototype_slot(
            stage,
            at.shaped
                .expect("a prototype slot read follows the guard of the holder's shape"),
            slot,
            miss,
        ),
        IcOp::PrototypeConstants(values) => prototype_constants(
            stage,
            at.shaped
                .expect("a prototype's constants follow the guard of the receiver's shape"),
            values,
            miss,
        ),
        IcOp::HolderConstant(key) => holder_constant(
            stage,
            at.shaped
                .expect("a holder's constant follows the guard of the receiver's shape"),
            key,
            miss,
        ),
        other_kinds!(loads) => unreachable!("`run_op` routes only loads here"),
    };
    core::ops::ControlFlow::Break(read)
}

/// The reads a prototype hint or a getter answered for the record `record`: each ends the read.
#[inline(always)]
fn run_held_op<S: ArenaStage>(
    stage: &mut S,
    op: &IcOp<'_>,
    record: S::Word,
    miss: S::Miss,
) -> core::ops::ControlFlow<Option<S::Word>> {
    let read = match *op {
        IcOp::Held {
            guard,
            watch,
            value,
        } => holder_read_watched(stage, record, guard, watch, value, miss),
        IcOp::HeldString { watch, value } => string_read_watched(stage, record, watch, value, miss),
        IcOp::HeldNumber { watch, value } => number_read_watched(stage, record, watch, value, miss),
        IcOp::GetterOwn { guard, watch, slot } => {
            getter_own_read_watched(stage, record, guard, watch, slot, miss)
        }
        other_kinds!(held) => unreachable!("`run_op` routes only held reads here"),
    };
    core::ops::ControlFlow::Break(read)
}

/// The reads of the record's own constant, array length or string length: each ends the read.
#[inline(always)]
fn run_own_op<S: Stage>(
    stage: &mut S,
    op: &IcOp<'_>,
    record: S::Word,
    miss: S::Miss,
) -> core::ops::ControlFlow<Option<S::Word>> {
    let read = match *op {
        IcOp::OwnConstant {
            record: id,
            watch,
            value,
        } => own_constant_read_watched(stage, record, id, watch, value, miss),
        IcOp::ArrayLength { records } => {
            let records = site_word(stage, records);
            super::super::elements::array_length(stage, records, record, miss)
        }
        IcOp::StringLength { strings } => {
            let strings = StringBases {
                records: site_word(stage, strings.records),
                latin1: site_word(stage, strings.latin1),
                wide: site_word(stage, strings.wide),
            };
            super::super::string_length::string_length(stage, strings, record, miss)
        }
        other_kinds!(own) => unreachable!("`run_op` routes only own reads here"),
    };
    core::ops::ControlFlow::Break(read)
}
