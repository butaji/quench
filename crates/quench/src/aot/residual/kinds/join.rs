//! The join of two kinds (`Val::join`, `Val::hull`): the rules a point's paths meet by, and the widening that ends a chain.
use super::*;

/// The join of two int32-ranked kinds: a residue where either is one (at least every int32), else an
/// int32 of the widened range (`widened`).
fn integers(left: &Val, right: &Val, widen: Widen) -> Val {
    let (Some(a), Some(b)) = (left.range(), right.range()) else {
        return INT32;
    };
    match (left, right) {
        (Val::Wrapped(_), _) | (_, Val::Wrapped(_)) => {
            Val::Wrapped(widen(a, b).join(IntRange::FULL))
        }
        _ => Val::Int(
            widen(a, b)
                .intersect(IntRange::FULL)
                .unwrap_or(IntRange::FULL),
        ),
    }
}

/// How a join meets two ranges: widened (`widened`) or their hull (`IntRange::join`).
type Widen = fn(IntRange, IntRange) -> IntRange;

/// The join of `a`, what a point held, and `b`, what reaches it now: `a` where it holds `b`, else their hull with each
/// bound that grew moved out to the nearest program constant past it, or else to an end of a two's complement width of
/// twice its bits (`-2^bits` below, `2^bits - 1` above; 0 where the bound stays on its side of 0; within int32 where it
/// was), so a chain of joins (a loop's, or a counter field's across rounds) ends within the constants plus five steps.
/// A comparison narrows a widened index again where it is tested (`super::super::ops::bounded`), and a forward join keeps that
/// (`Val::hull`).
fn widened(a: IntRange, b: IntRange) -> IntRange {
    if a.contains(b) {
        return a;
    }
    let hull = a.join(b);
    // A bound that grew stops first at the nearest int32 constant of the program past it (widening with
    // thresholds): a join of the constants a program passes (ids, sizes) keeps their hull, which an index into a
    // literal of that size needs, and a chain of joins still ends, the thresholds being finite.
    let (low, high) = threshold_stops(hull);
    IntRange {
        min: widened_low(a.min, hull.min, low),
        max: widened_high(a.max, hull.max, high),
    }
}

/// The nearest thresholds past a hull's bounds: the one at or below its low bound and the one at or above its high bound
/// (the compared constants alone, once the late rounds run, `LATE_WIDENING`).
fn threshold_stops(hull: IntRange) -> (Option<i64>, Option<i64>) {
    THRESHOLDS.with(|thresholds| {
        let thresholds = thresholds.borrow();
        let thresholds = &thresholds[usize::from(LATE_WIDENING.with(std::cell::Cell::get))];
        (
            thresholds
                .iter()
                .rev()
                .copied()
                .find(|t| *t <= hull.min && *t >= 0),
            thresholds
                .iter()
                .copied()
                .find(|t| *t >= hull.max && *t > 0),
        )
    })
}

/// The low bound a widening leaves at: `old` where the join keeps it, else the stop `low` or the power of two past `min`.
fn widened_low(old: i64, min: i64, low: Option<i64>) -> i64 {
    match min {
        min if min == old => min,
        min if min >= 0 => low.unwrap_or(0),
        min => (min + 1)
            .checked_neg()
            .map_or(i64::MIN, |magnitude| -power_past(magnitude))
            .max(if min >= IntRange::FULL.min {
                IntRange::FULL.min
            } else {
                i64::MIN
            }),
    }
}

/// The high bound a widening leaves at: `old` where the join keeps it, else the stop `high` or the power of two past `max`.
fn widened_high(old: i64, max: i64, high: Option<i64>) -> i64 {
    match max {
        max if max == old => max,
        max if max <= 0 => 0,
        max => high
            .filter(|t| *t < power_past(max).saturating_sub(1))
            .unwrap_or_else(|| power_past(max).saturating_sub(1))
            .min(if max <= IntRange::FULL.max {
                IntRange::FULL.max
            } else {
                i64::MAX
            }),
    }
}

/// The unit a width's power of two is shifted from (`power_past`).
const WIDTH_UNIT: i64 = 1;
/// How many times a chain of joins multiplies a magnitude's bit length in a round (`power_past`).
const BIT_GROWTH_FACTOR: u32 = 2;

/// The power of two past the magnitude `bound` at twice its bit length, saturating: a chain of joins doubles the bits a
/// round, so it reaches int32's end within five rounds where the bits a round would take thirty-one.
fn power_past(bound: i64) -> i64 {
    WIDTH_UNIT
        .checked_shl(BIT_GROWTH_FACTOR * (u64::BITS - bound.unsigned_abs().leading_zeros()))
        .filter(|power| *power > 0)
        .unwrap_or(i64::MAX)
}

/// The join of two strings built of the same pieces: each value piece of the join of its kinds
/// (one `+` operand reached with a constant's kind on one path and a wider one on another).
fn concat(a: &[Piece], b: &[Piece]) -> Val {
    let joined: Option<Vec<Piece>> = a
        .iter()
        .zip(b)
        .map(|pair| match pair {
            (Piece::Text(x), Piece::Text(y)) if x == y => Some(Piece::Text(x.clone())),
            (
                Piece::Value { pc, side, kind: x },
                Piece::Value {
                    pc: other_pc,
                    side: other_side,
                    kind: y,
                },
            ) if pc == other_pc && side == other_side => Some(Piece::Value {
                pc: *pc,
                side: *side,
                kind: x.join(y),
            })
            .filter(|piece| !matches!(piece, Piece::Value { kind: Val::Top, .. })),
            _ => None,
        })
        .collect();
    joined.map_or(Val::Top, |pieces| Val::Concat(pieces.into()))
}

impl Val {
    pub(in crate::aot::residual) fn join(&self, other: &Self) -> Self {
        self.merged(other, widened)
    }

    /// The join of `self` and `other` with no bound rounded out (`IntRange::join`): where control arrives other than by
    /// a back edge, which `join` widens, so a range a comparison narrowed stays narrowed past the branch.
    pub(in crate::aot::residual) fn hull(&self, other: &Self) -> Self {
        self.merged(other, IntRange::join)
    }

    /// The join of `self` and `other`: the first of the rules below that holds, in this order. Each rule joins a pair of
    /// kinds of one shape; the last joins whatever the others leave.
    fn merged(&self, other: &Self, widen: Widen) -> Self {
        let (left, right) = (self, other);
        unset_or_equal(left, right)
            .or_else(|| absent_join(left, right, widen))
            .or_else(|| object_join(left, right))
            .or_else(|| closure_join(left, right))
            .or_else(|| sequence_join(left, right, widen))
            .or_else(|| numeric_join(left, right, widen))
            .unwrap_or_else(|| kinds_join(left, right))
    }
}

/// A register no path defined joins to the other kind, and equal kinds join to themselves.
fn unset_or_equal(left: &Val, right: &Val) -> Option<Val> {
    match (left, right) {
        (Val::Unset, value) | (value, Val::Unset) => Some(value.clone()),
        _ => (left == right).then(|| left.clone()),
    }
}

/// The join of an int32 kind or a Number with `undefined` or `null`: `optional`, then `number_optional`.
fn absent_join(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    optional(left, right, widen).or_else(|| number_optional(left, right))
}

/// The join of object kinds with `undefined` or `null`, or of objects of one class: `absent_objects`, `null_object`,
/// then `same_class`.
fn object_join(left: &Val, right: &Val) -> Option<Val> {
    absent_objects(left, right)
        .or_else(|| null_object(left, right))
        .or_else(|| same_class(left, right))
}

/// `undefined` joined into `null` or an object kind is a word 0 too, read only where it reads as `null` does.
fn absent_objects(left: &Val, right: &Val) -> Option<Val> {
    (left.nullish() && right.nullish() && (left.undefined() || right.undefined())).then(|| {
        match (left.class(), right.class()) {
            (Some(a), Some(b)) if a != b => super::super::union::nullable(&[a], &[b], true),
            (a, b) => Val::Nullish(a.or(b)),
        }
    })
}

/// `null` joined into an object of one class: a `Ref` of that class.
fn null_object(left: &Val, right: &Val) -> Option<Val> {
    match (left, right) {
        (Val::Null, object) | (object, Val::Null) if object.class().is_some() => {
            Some(Val::Ref(object.class().unwrap_or_default()))
        }
        _ => None,
    }
}

/// Objects of one class: a `Ref` of that class.
fn same_class(left: &Val, right: &Val) -> Option<Val> {
    (left.class().is_some() && left.class() == right.class())
        .then(|| Val::Ref(left.class().unwrap_or_default()))
}

/// The join of closure kinds: `bound_closure`, then `method_join`, then the set of both's functions (`closures`).
fn closure_join(left: &Val, right: &Val) -> Option<Val> {
    bound_closure(left, right)
        .or_else(|| method_join(left, right))
        .or_else(|| {
            (left.closures().is_some() && right.closures().is_some()).then(|| closures(left, right))
        })
}

/// A closure a later round finds keeps a record (`super::super::heap::Facts::records`) is that record's: a round before the boxing was
/// proven saw it bare, so the bound form is the one above it.
fn bound_closure(left: &Val, right: &Val) -> Option<Val> {
    match (left, right) {
        (Val::Closure(a), Val::Bound(b)) | (Val::Bound(b), Val::Closure(a)) if a == b => {
            Some(Val::Bound(*a))
        }
        _ => None,
    }
}

/// A method read of one class's object a round before its receiver joined into a union read the class's closure: the
/// union's method (`Val::Method`) is above it, the closure the receiver's class picks. An `undefined` (or a maybe-`undefined`
/// object) joins no method read: its call would not test the absence.
fn method_join(left: &Val, right: &Val) -> Option<Val> {
    let method = |kind: &Val, other: &Val| match kind {
        Val::Method(atom)
            if other.closures().is_some()
                && !matches!(other, Val::Undefined | Val::Nullish(None)) =>
        {
            Some(Val::Method(*atom))
        }
        _ => None,
    };
    method(left, right).or_else(|| method(right, left))
}

/// The join of sequences: arrays of sites, strings, booleans, and indices below one array's length (`index_join`).
fn sequence_join(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    array_join(left, right)
        .or_else(|| string_join(left, right))
        .or_else(|| bool_join(left, right))
        .or_else(|| index_join(left, right, widen))
}

/// The join of array kinds: one site is that literal's array, several are the growing arrays of all of them.
fn array_join(left: &Val, right: &Val) -> Option<Val> {
    let (Some(mut sites), Some(more)) = (left.array_sites(), right.array_sites()) else {
        return None;
    };
    sites.extend(more);
    sites.sort_unstable();
    sites.dedup();
    Some(match sites.as_slice() {
        [site] => Val::Array(site.0, site.1),
        _ => Val::Arrays(Rc::from(sites)),
    })
}

/// Concatenations of one shape stay one, their captures joined; strings that differ otherwise, or one the
/// build does not hold whole, are one word, its pointer.
fn string_join(left: &Val, right: &Val) -> Option<Val> {
    (left.string() && right.string()).then(|| match (left, right) {
        (Val::Concat(a), Val::Concat(b)) if a.len() == b.len() => match concat(a, b) {
            Val::Top => Val::Str,
            joined => joined,
        },
        _ => Val::Str,
    })
}

/// Booleans the build knows on different paths, or one it does not: a byte, 0 or 1.
fn bool_join(left: &Val, right: &Val) -> Option<Val> {
    matches!(
        (left, right),
        (Val::Bool(_) | Val::Boolean, Val::Bool(_) | Val::Boolean)
    )
    .then_some(Val::Boolean)
}

/// Two indices below one array's length stay below it: below a length, which is at most int32's largest.
fn index_join(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    match (left, right) {
        (Val::Below(bound, a), Val::Below(other, b)) if bound == other => {
            let indices = IntRange::bounds(0, IntRange::FULL.max - 1).unwrap_or(IntRange::FULL);
            Some(Val::Below(
                *bound,
                widen(*a, *b).intersect(indices).unwrap_or(indices),
            ))
        }
        _ => None,
    }
}

/// The join of numeric kinds: int32s as `integers`, integers as `integer_hull`, and intervals as their hull (`reals`).
fn numeric_join(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    (left.rank() == Some(RANK_INT32) && right.rank() == Some(RANK_INT32))
        .then(|| integers(left, right, widen))
        .or_else(|| integer_hull(left, right, widen))
        .or_else(|| super::super::reals::hull(left, right))
}

/// The join of kinds no rule above unites: a union of their objects' classes, a rank's wider kind, or a nullable union.
fn kinds_join(left: &Val, right: &Val) -> Val {
    match (left.objects(), right.objects(), left.rank(), right.rank()) {
        (Some(a), Some(b), ..) => super::super::union::union(a, b),
        (_, _, Some(a), Some(b)) => Val::of_rank(a.max(b)),
        // Objects of classes that differ, where either may be absent: a union that may be `null` or `undefined`.
        _ => match (left.nullable_objects(), right.nullable_objects()) {
            (Some((a, x)), Some((b, y))) if !a.is_empty() || !b.is_empty() => {
                super::super::union::nullable(a, b, x || y)
            }
            _ => Val::Top,
        },
    }
}

/// The join of two integer values one of which is an `Integer`: their hull, widened as the int32 joins are, as an `Integer`.
/// Both lie within `IntRange::EXACT` (an `Integer` does, and an int32), so their join does too: a widening past it is
/// clamped there, which bounds the chain of joins. `None` unless both are integers and one is an `Integer`.
fn integer_hull(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    let integral = matches!(left, Val::Integer(_)) || matches!(right, Val::Integer(_));
    let (a, b) = (left.integer()?, right.integer()?);
    if !integral {
        return None;
    }
    Some(
        widen(a, b)
            .intersect(IntRange::EXACT)
            .map_or(Val::Number, Val::Integer),
    )
}

/// The lesser of two binary64s in the total order, where `-0` is below `+0` (`f64::min` leaves the zeros' order open).
pub(in crate::aot::residual) fn total_min(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_gt() {
        b
    } else {
        a
    }
}

/// The greater of two binary64s in the total order (`total_min`).
pub(in crate::aot::residual) fn total_max(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_lt() {
        b
    } else {
        a
    }
}

/// The join of an int32 kind and `undefined` or `null` (or an `Optional`): an `Optional` of the widened range,
/// `null` among its values where either may be `null`; `None` where neither side may be absent or one is no int32.
fn optional(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    // A part's int32 range (none for an absent value), whether it may be absent, and whether it may be `null`.
    let part = |kind: &Val| match kind {
        Val::Int(_) | Val::Below(..) | Val::Length(_) => Some((kind.range(), false, false)),
        Val::Optional(range, null) => Some((Some(*range), true, *null)),
        Val::Undefined => Some((None, true, false)),
        Val::Null | Val::Nullish(None) => Some((None, true, true)),
        _ => None,
    };
    let ((a, a_absent, a_null), (b, b_absent, b_null)) = (part(left)?, part(right)?);
    if !a_absent && !b_absent {
        return None;
    }
    let range = match (a, b) {
        (Some(a), Some(b)) => widen(a, b).intersect(IntRange::FULL)?,
        (Some(range), None) | (None, Some(range)) => range,
        (None, None) => return None,
    };
    Some(Val::Optional(range, a_null || b_null))
}

/// The join of a binary64 Number (or an int32 kind) and `undefined` or `null`, one of which is absent where the other is a
/// Number: a `NumberOptional`, `null` among its values where either may be. `None` where neither side may be absent,
/// or both are int32s (`optional`'s).
fn number_optional(left: &Val, right: &Val) -> Option<Val> {
    // A part's whether it may be absent, and whether it may be `null`; `None` for a kind that is no Number.
    let part = |kind: &Val| match kind {
        Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Int(_)
        | Val::Below(..)
        | Val::Length(_) => Some((false, false)),
        Val::NumberOptional(null) | Val::Optional(_, null) => Some((true, *null)),
        Val::Undefined => Some((true, false)),
        Val::Null | Val::Nullish(None) => Some((true, true)),
        _ => None,
    };
    let ((a_absent, a_null), (b_absent, b_null)) = (part(left)?, part(right)?);
    let numeric =
        |kind: &Val| kind.rank() == Some(RANK_NUMBER) || matches!(kind, Val::NumberOptional(_));
    ((a_absent || b_absent) && (numeric(left) || numeric(right)))
        .then(|| Val::NumberOptional(a_null || b_null))
}

/// The most functions a closure set holds: its word's tag has three bits (`closed_code::CLOSURE_TAG_MASK`), 0 for none.
const MOST_CLOSURES: usize = 7;

/// The join of two closure kinds of which neither is the other's: the set of both's functions, maybe `null` where
/// either may be; `Top` past `MOST_CLOSURES`.
fn closures(left: &Val, right: &Val) -> Val {
    let ((a, a_null), (b, b_null)) = (
        left.closures().unwrap_or((&[], false)),
        right.closures().unwrap_or((&[], false)),
    );
    let mut functions: Vec<u32> = a.iter().chain(b).copied().collect();
    functions.sort_unstable();
    functions.dedup();
    if functions.len() > MOST_CLOSURES {
        return Val::Top;
    }
    Val::Closures(functions.into(), a_null || b_null)
}
