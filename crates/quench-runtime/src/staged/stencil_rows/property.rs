//! The property rows of a stencil: a named read or store through the site the stencil's entry
//! holds (lookup, atom and site zero), run as the row's property step.

use crate::bytecode::Atom;
use crate::staged::op_kind::kind_types::{FieldGetHostFields, GetFieldFields, SetFieldFields, StoreFieldFields};
use super::super::property;
use super::super::{NumericFrame, NumericStage, Step};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;

/// `GetField` of `base` read into `destination` through the site's entry (lookup zero), run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_field_read_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: FieldBase,
    destination: Register,
) -> Step<S::Word, F::Control> {
    property::get_step(
        stage,
        frame,
        GetFieldFields {
            base,
            lookup: FieldLookup::Site(0),
            destination,
        },
        frame.miss(),
    )
}

/// `SetField` of `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_field_set_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Option<Register>,
) -> Step<S::Word, F::Control> {
    property::set_step(
        stage,
        frame,
        SetFieldFields {
            value,
            base,
            atom: Atom::from_raw(0),
            site: 0,
            strict: false,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}

/// `FieldGetHost` of `object` read through the frame's site probe, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_host_read_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
) -> Step<S::Word, F::Control> {
    property::host_get_step(
        stage,
        frame,
        FieldGetHostFields {
            object,
            atom: Atom::from_raw(0),
            site: 0,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}

/// `StoreField` of the word `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_host_store_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    value: S::Word,
) -> Step<S::Word, F::Control> {
    property::store_step(
        stage,
        frame,
        StoreFieldFields {
            base,
            value,
            fact: Type::ANY,
            atom: Atom::from_raw(0),
            site: 0,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}
