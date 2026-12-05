//! The property rows of a stencil: a named read or store through the site the stencil's entry
//! holds (lookup, atom and site zero), run as the row's property step.

use super::super::property::property_step_of;
use super::super::{NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;

/// `GetField` of `base` read into `destination` through the site's entry (lookup zero), run as its property step.
#[inline(always)]
pub(crate) fn step_field_read_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: FieldBase,
    destination: Register,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GetField {
            base,
            lookup: FieldLookup::Site(0),
            destination,
        },
    )
}

/// `SetField` of `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[inline(always)]
pub(crate) fn step_field_set_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Option<Register>,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::SetField {
            value,
            base,
            atom: 0,
            site: 0,
            strict: false,
        },
    )
}

/// `FieldGetHost` of `object` read through the frame's site probe, run as its property step.
#[inline(always)]
pub(crate) fn step_host_read_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::FieldGetHost {
            object,
            atom: 0,
            site: 0,
        },
    )
}

/// `StoreField` of the word `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[inline(always)]
pub(crate) fn step_host_store_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    value: S::Word,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::StoreField {
            base,
            value,
            fact: Type::ANY,
            atom: 0,
            site: 0,
        },
    )
}
