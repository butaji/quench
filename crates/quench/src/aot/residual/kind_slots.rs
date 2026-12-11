//! A register's kind as the slot the abstract stage reads (`staged::abstract_frame::Slot`), and back:
//! an int32 range as its int32 words, a Number's bounds as its binary64 Numbers, in the
//! representation the kind names (`Rep`). The product stage's facts half reads a register's slot, so
//! a guard the kind decides folds in the row that would emit it; a Number row run over its operands'
//! slots (`ops::rows`) gives the kind it defines.

use super::kinds::{RANK_INT32, RANK_OPTIONAL, Val};
use quench_layers::engine::closed::{Rep, rep_slot};
use quench_runtime::staged::Constant;
use quench_runtime::staged::abstract_frame::{Slot, constant_word};
use quench_runtime::typed_ir::{IntRange, Reals, Type};

/// The representation a register or local of kind `kind` holds its value in.
pub(super) fn rep_of(kind: &Val) -> Rep {
    match kind {
        kind if kind.held_pair() => Rep::Static,
        Val::Null => Rep::Word,
        kind if kind.is_pointer() => Rep::Word,
        Val::Boolean | Val::StringProbe(_) => Rep::Byte,
        kind => match kind.held_rank() {
            Some(RANK_INT32) => Rep::Int32,
            Some(RANK_OPTIONAL) => Rep::Optional,
            Some(_) => Rep::Float64,
            None => Rep::Static,
        },
    }
}

/// The slot of a register of kind `kind`, held in representation `rep`, where the kind is finer than
/// the representation. An int32 kind past int32 (`Val::Wrapped`) holds its low 32 bits: any int32.
pub(super) fn slot_of(kind: &Val, rep: Rep) -> Option<Slot> {
    match rep {
        Rep::Int32 => kind.range().map(|range| {
            Slot::of_ints(
                Some(range)
                    .filter(IntRange::fits_int32)
                    .unwrap_or(IntRange::FULL),
            )
        }),
        Rep::Float64 => reals_of(kind).map(Slot::of_reals),
        _ => None,
    }
}

/// The slot of an operand of kind `kind`, or of the Number `constant` where the build holds it.
pub(super) fn operand_slot(kind: &Val, constant: Option<f64>) -> Slot {
    if let Some(number) = constant {
        let (value, ty) = constant_word(Constant::untyped(quench_runtime::Value::number(number)));
        return Slot { value, ty };
    }
    let rep = rep_of(kind);
    slot_of(kind, rep).unwrap_or_else(|| rep_slot(rep, None))
}

/// The kind a slot proves: an int32 range, or the Numbers a binary64 may be; `None` for a slot of no
/// Number type.
pub(super) fn kind_of(slot: Slot) -> Option<Val> {
    if let Some(range) = slot.ty.int_range() {
        return Some(Val::Int(range));
    }
    let reals = slot.value.reals();
    slot.ty.is_subtype(Type::NUMBER).then(|| reals_kind(reals))
}

/// The Numbers an operand of kind `kind` widens to: an int32's integers, a binary64 kind's Numbers,
/// or every Number.
pub(super) fn number_reals(kind: &Val) -> Reals {
    match *kind {
        Val::Int(range) => Reals::of_ints(range),
        ref kind => reals_of(kind).unwrap_or(Reals::ANY),
    }
}

/// The kind of a Number result that is one of `reals`: an int32 where every member is one, else its
/// binary64 kind.
pub(super) fn number_kind(reals: Reals) -> Val {
    reals.int32().map_or_else(|| reals_kind(reals), Val::Int)
}

/// The kind of a binary64 that is one of `reals`: every Number, the integers (or infinities) its
/// saturating conversion bounds (`Val::Integer`), or its interval.
fn reals_kind(reals: Reals) -> Val {
    match (reals == Reals::ANY, reals.integral && !reals.nan) {
        (true, _) => Val::Number,
        (false, true) => Val::Integer(IntRange {
            min: reals.low as i64,
            max: reals.high as i64,
        }),
        (false, false) => Val::Real(reals.low, reals.high, reals.negative_zero, reals.nan),
    }
}

/// The Numbers of a binary64 kind.
fn reals_of(kind: &Val) -> Option<Reals> {
    Some(match *kind {
        Val::Integer(range) => integers(range),
        Val::Real(low, high, negative_zero, nan) => Reals {
            low,
            high,
            negative_zero,
            nan,
            integral: false,
        },
        _ => return None,
    })
}

/// The Numbers of an integral kind: the integers of `range`, an infinity where the range reaches the
/// end its saturating conversion stops at, and `-0` where zero is a member (a product of `0` by a
/// negative integer).
fn integers(range: IntRange) -> Reals {
    let end = |bound: i64, infinity: f64| match bound == i64::MIN || bound == i64::MAX {
        true => infinity,
        false => bound as f64,
    };
    Reals {
        low: end(range.min, f64::NEG_INFINITY),
        high: end(range.max, f64::INFINITY),
        negative_zero: range.min <= 0 && range.max >= 0,
        nan: false,
        integral: true,
    }
}
