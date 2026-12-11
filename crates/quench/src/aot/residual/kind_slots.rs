//! A register's kind as the slot the product stage's facts half reads (`staged::guided`): an int32
//! range as its int32 words, a Number's bounds as its binary64 Numbers, in the representation the
//! kind names (`Rep`), so a guard the kind decides folds in the row that would emit it.

use super::kinds::Val;
use quench_layers::engine::closed::Rep;
use quench_runtime::staged::abstract_frame::Slot;
use quench_runtime::typed_ir::{IntRange, Reals};

/// The slot of a register of kind `kind`, held in representation `rep`, where the kind is finer than
/// the representation.
pub(super) fn slot_of(kind: &Val, rep: Rep) -> Option<Slot> {
    Some(match (kind, rep) {
        (Val::Int(range), Rep::Int32) => Slot::of_ints(*range),
        (Val::Int(range), Rep::Float64) => Slot::of_reals(Reals::of_ints(*range)),
        (Val::Integer(range), Rep::Float64) => Slot::of_reals(integers(*range)),
        (&Val::Real(low, high, negative_zero, nan), Rep::Float64) => Slot::of_reals(Reals {
            low,
            high,
            negative_zero,
            nan,
            integral: false,
        }),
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
