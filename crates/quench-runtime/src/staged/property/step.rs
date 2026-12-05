//! The property operations as staged rows: each operation's admission under its kind, then the
//! word its plan or its frame produces. The stores go through `property_write`.

use super::super::{
    CallOut, NumericFrame, NumericStage, Operation, Step, callout, op_kind, property_write,
};
use super::Owner;
use super::read::get_field;
use crate::bytecode::Register;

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
        _ => outside_step::<KIND, S>(),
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

/// `GetField`: the read through the site's plan; where the plan leaves, the VM's named read.
#[inline(always)]
fn get_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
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
            None => callout::loading(stage, frame, CallOut::LoadField { lookup }, destination),
        }
    } else {
        unreachable!()
    }
}

/// `SetField`: the store in place by the site's plan; where the plan leaves, the VM's named
/// store. A store to `this` has no base register: the VM takes `this` where the frame holds it
/// (`Frame::this_value`).
#[inline(always)]
fn set_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::SET_FIELD]) } {
        let Operation::SetField {
            value,
            base,
            atom,
            site,
            strict,
        } = operation
        else {
            unreachable!()
        };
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
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::STORE_FIELD]) } {
        let Operation::StoreField {
            base,
            value,
            fact,
            atom,
            site,
        } = operation
        else {
            unreachable!()
        };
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
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::FIELD_GET_HOST]) } {
        let Operation::FieldGetHost { object, atom, site } = operation else {
            unreachable!()
        };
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
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::FIELD_ADD]) } {
        let Operation::FieldAdd {
            object,
            atom,
            site,
            value,
        } = operation
        else {
            unreachable!()
        };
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
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<S::Word> {
    if const { op_kind::admits(KIND, &[op_kind::INDEX_GET_HOST]) } {
        let Operation::IndexGetHost { base, key } = operation else {
            unreachable!()
        };
        frame.index_get_host(stage, base, key, miss)
    } else {
        unreachable!()
    }
}

/// The operations of no kind the property rows admit under `KIND`: none reaches a property row.
#[inline(always)]
fn outside_step<const KIND: u16, S: NumericStage>() -> Option<S::Word> {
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
