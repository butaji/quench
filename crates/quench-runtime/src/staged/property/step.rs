//! The property operations as staged rows: each operation's admission under its kind, then the
//! word its plan or its frame produces. The stores go through `property_write`.

use super::super::{
    CallOut, NumericFrame, NumericStage, Operation, Step, callout, op_kind, property_write,
};
use super::Owner;
use super::read::get_field;
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;

/// The property operations of `step`: the word each produces, or `Unresolved` where the
/// frame holds no plan or callout for it.
#[inline(always)]
// HAND-WRITTEN [Operation FieldAdd; Operation FieldGetHost; Operation GetField; Operation IndexGetHost; Operation SetField; Operation StoreField]
// Why: matches six property operation kinds by hand, deciding each one's stage handling inside the property module.
// Delete by: each row should carry its own stage step in staged/property.rs, so this kind match becomes a row query.
pub(in crate::staged) fn property_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let word = match operation {
        // A read its plan leaves is the VM's named read, where the frame takes it (`CallOut::LoadField`).
        Operation::GetField {
            base,
            lookup,
            destination,
        } => {
            return get_step::<KIND, S, F>(stage, frame, (base, lookup, destination), miss);
        }
        // A store its plan leaves is the VM's named store, where the frame takes it (`CallOut::StoreField`). A store
        // to `this` has no base register: the VM takes `this` where the frame holds it (`Frame::this_value`).
        Operation::SetField {
            value,
            base,
            atom,
            site,
            strict,
        } => set_step::<KIND, S, F>(stage, frame, (value, base, atom, site, strict), miss),
        Operation::StoreField {
            base,
            value,
            fact,
            atom,
            site,
        } => store_step::<KIND, S, F>(stage, frame, base, (value, fact), (atom, site), miss),
        Operation::FieldGetHost { object, atom, site } => {
            host_get_step::<KIND, S, F>(stage, frame, (object, atom, site), miss)
        }
        Operation::FieldAdd {
            object,
            atom,
            site,
            value,
        } => add_step::<KIND, S, F>(stage, frame, (object, atom, site, value), miss),
        Operation::IndexGetHost { base, key } => {
            index_step::<KIND, S, F>(stage, frame, (base, key), miss)
        }
        _ => {
            if const {
                op_kind::outside(
                    KIND,
                    &[
                        op_kind::GET_FIELD,
                        op_kind::SET_FIELD,
                        op_kind::STORE_FIELD,
                        op_kind::FIELD_GET_HOST,
                        op_kind::FIELD_ADD,
                        op_kind::INDEX_GET_HOST,
                    ],
                )
            } {
                None
            } else {
                unreachable!()
            }
        }
    };
    word.map_or(Step::Unresolved, Step::Value)
}

/// `property_step_of` for any operation.
#[inline(always)]
pub(super) fn property_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    property_step_of::<{ op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `GetField`: the read through the site's plan, else the VM's named read.
#[inline(always)]
fn get_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, lookup, destination): (FieldBase, FieldLookup, Register),
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    if const { op_kind::admits(KIND, &[op_kind::GET_FIELD]) } {
        match get_field(stage, frame, base, lookup, miss) {
            Some(word) => Step::Value(word),
            None => callout::loading(stage, frame, CallOut::LoadField { lookup }, destination),
        }
    } else {
        unreachable!()
    }
}

/// `SetField`: the store in place by the site's plan, else the VM's named store.
#[inline(always)]
fn set_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base, atom, site, strict): (Register, Option<Register>, u32, u16, bool),
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::SET_FIELD]) } {
        match property_write::set_field(stage, frame, (value, base), (atom, site), miss) {
            Some(word) => Some(word),
            None if base.is_some() => {
                store_callout(stage, frame, base, (value, atom, site, strict))
            }
            None => frame
                .this_value(stage)
                .and_then(|_| store_callout(stage, frame, base, (value, atom, site, strict))),
        }
    } else {
        unreachable!()
    }
}

/// The VM's named store of `value` to `atom` on `object` (`None` for `this`) through `site`.
#[inline(always)]
fn store_callout<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: Option<Register>,
    (value, atom, site, strict): (Register, u32, u16, bool),
) -> Option<S::Word> {
    callout::storing(
        stage,
        frame,
        CallOut::StoreField {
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
fn store_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    (value, fact): (S::Word, Type),
    (atom, site): (u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::STORE_FIELD]) } {
        property_write::store_word(stage, frame, base, (value, fact), (atom, site), miss)
    } else {
        unreachable!()
    }
}

/// `FieldGetHost`: the VM's read of an object no register names.
#[inline(always)]
fn host_get_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, atom, site): (S::Word, u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::FIELD_GET_HOST]) } {
        frame.field_probe(stage, Owner::Temporary, object, atom, site, miss)
    } else {
        unreachable!()
    }
}

/// `FieldAdd`: the VM's adding store, which produces the stored value.
#[inline(always)]
fn add_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, atom, site, value): (S::Word, u32, u16, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::FIELD_ADD]) } {
        frame
            .field_add(stage, object, atom, site, value, miss)
            .map(|()| value)
    } else {
        unreachable!()
    }
}

/// `IndexGetHost`: the VM's keyed read where no dense element read answers it.
#[inline(always)]
fn index_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, key): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::INDEX_GET_HOST]) } {
        frame.index_get_host(stage, base, key, miss)
    } else {
        unreachable!()
    }
}
