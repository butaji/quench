//! What a Number relation's outcome proves of its operands on each edge of the jump it decides:
//! the holding edge bounds each side by the other, and the failing edge holds the converse
//! relation, which for binary64s is exact only where neither side may be NaN (every relation
//! with a NaN fails). The intervals are the stage's (`IntRange`, `Reals`), so a narrowed operand
//! reads its bound in every later row.

use crate::typed_ir::{IntRange, Reals};
use crate::vm::operations::NumberRelation;

/// A relation the stage did not decide, kept for the jump that reads it: whether the jump's
/// condition is the relation (`holds`) or its negation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub relation: NumberRelation,
    pub int32: bool,
    pub holds: bool,
    /// The operand words the relation compared, left then right.
    pub words: [super::AbstractValue; 2],
}

/// The relation that holds where `relation` fails, on values that are no NaN.
fn converse(relation: NumberRelation) -> NumberRelation {
    match relation {
        NumberRelation::Equal => NumberRelation::NotEqual,
        NumberRelation::NotEqual => NumberRelation::Equal,
        NumberRelation::LessThan => NumberRelation::GreaterEqual,
        NumberRelation::LessEqual => NumberRelation::GreaterThan,
        NumberRelation::GreaterThan => NumberRelation::LessEqual,
        NumberRelation::GreaterEqual => NumberRelation::LessThan,
    }
}

/// `relation` with its operands swapped: `a < b` is `b > a`.
fn swapped(relation: NumberRelation) -> NumberRelation {
    match relation {
        NumberRelation::LessThan => NumberRelation::GreaterThan,
        NumberRelation::LessEqual => NumberRelation::GreaterEqual,
        NumberRelation::GreaterThan => NumberRelation::LessThan,
        NumberRelation::GreaterEqual => NumberRelation::LessEqual,
        symmetric => symmetric,
    }
}

/// The int32 range of `a` where `a relation b` holds for some member of `b`; `None` where none.
fn int_side(relation: NumberRelation, a: IntRange, b: IntRange) -> Option<IntRange> {
    let below = |max: i64| a.intersect(IntRange { min: i64::MIN, max });
    let above = |min: i64| a.intersect(IntRange { min, max: i64::MAX });
    match relation {
        NumberRelation::Equal => a.intersect(b),
        NumberRelation::NotEqual if b.min == b.max && a.min == b.min => above(a.min + 1),
        NumberRelation::NotEqual if b.min == b.max && a.max == b.min => below(a.max - 1),
        NumberRelation::NotEqual => Some(a),
        NumberRelation::LessThan => below(b.max - 1),
        NumberRelation::LessEqual => below(b.max),
        NumberRelation::GreaterThan => above(b.min + 1),
        NumberRelation::GreaterEqual => above(b.min),
    }
}

/// The int32 ranges of both operands on the edge where the relation `holds` or fails.
pub fn ints(relation: NumberRelation, holds: bool, [a, b]: [IntRange; 2]) -> [Option<IntRange>; 2] {
    let relation = if holds { relation } else { converse(relation) };
    [int_side(relation, a, b), int_side(swapped(relation), b, a)]
}

/// The Numbers of `a` where `a relation b` holds for some non-NaN member of `b`: no NaN, and
/// bounded by `b` (a strict relation keeps the bound, which is sound).
fn real_side(relation: NumberRelation, a: Reals, b: Reals) -> Reals {
    if relation == NumberRelation::NotEqual {
        return a;
    }
    let number = Reals { nan: false, ..a };
    let mut side = number;
    match relation {
        NumberRelation::Equal => {
            side.low = number.low.max(b.low);
            side.high = number.high.min(b.high);
        }
        NumberRelation::NotEqual => {}
        NumberRelation::LessThan | NumberRelation::LessEqual => side.high = number.high.min(b.high),
        NumberRelation::GreaterThan | NumberRelation::GreaterEqual => {
            side.low = number.low.max(b.low)
        }
    }
    side
}

/// The Numbers of both operands on the edge where the relation `holds` or fails; the failing
/// edge of a pair that may hold a NaN proves nothing.
pub fn reals(relation: NumberRelation, holds: bool, [a, b]: [Reals; 2]) -> Option<[Reals; 2]> {
    if !holds && (a.nan || b.nan) {
        return None;
    }
    // Representation does not change the order of exact int32 numbers.
    if let (Some(left), Some(right)) = (a.int32(), b.int32()) {
        let [x, y] = ints(relation, holds, [left, right]);
        return Some([Reals::of_ints(x?), Reals::of_ints(y?)]);
    }
    let relation = if holds { relation } else { converse(relation) };
    Some([
        real_side(relation, a, b),
        real_side(swapped(relation), b, a),
    ])
}
