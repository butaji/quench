//! The join of two kinds (`Val::join`, `Val::hull`): ranges widened to the program's thresholds, the int32 and Number
//! families' joins, absent values, references, closures, arrays, strings, and indices below a length.
use super::*;

/// The bit length a widened bound's width is past its magnitude: twice the bits (`width_past`).
const WIDTH_BITS_PER_BIT: u32 = 2;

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
/// A comparison narrows a widened index again where it is tested (`ops::bounded`), and a forward join keeps that
/// (`Val::hull`).
fn widened(a: IntRange, b: IntRange) -> IntRange {
    if a.contains(b) {
        return a;
    }
    crate::aot::residual::reuse::note(|reads| reads.widened = true);
    let hull = a.join(b);
    let (low, high) = nearest_thresholds(hull);
    IntRange {
        min: widened_min(a, hull, low),
        max: widened_max(a, hull, high),
    }
}

/// The nearest program thresholds past each end of `hull`: the greatest at or below its min (above 0) and the least at or
/// above its max (above 0), of the early or the late set (`LATE_WIDENING`). A bound that grew stops there first, so a join
/// of the constants a program passes (ids, sizes) keeps their hull, and a chain of joins still ends, the thresholds being
/// finite.
fn nearest_thresholds(hull: IntRange) -> (Option<i64>, Option<i64>) {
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

/// The power of two past the magnitude `bound`, at `WIDTH_BITS_PER_BIT` times its bit length, saturating: a chain of joins
/// doubles the bits a round, so it reaches int32's end within five rounds where the bits a round would take thirty-one.
fn width_past(bound: i64) -> i64 {
    1_i64
        .checked_shl(WIDTH_BITS_PER_BIT * (u64::BITS - bound.unsigned_abs().leading_zeros()))
        .filter(|power| *power > 0)
        .unwrap_or(i64::MAX)
}

/// The lower bound of a join's hull: `a`'s own where it did not grow, the nearest threshold (or 0) where a grown bound is at
/// or above 0, else the width past it, within int32 where it was.
fn widened_min(a: IntRange, hull: IntRange, low: Option<i64>) -> i64 {
    match hull.min {
        min if min == a.min => min,
        min if min >= 0 => low.unwrap_or(0),
        min => (min + 1)
            .checked_neg()
            .map_or(i64::MIN, |magnitude| -width_past(magnitude))
            .max(if min >= IntRange::FULL.min {
                IntRange::FULL.min
            } else {
                i64::MIN
            }),
    }
}

/// The upper bound of a join's hull: `a`'s own where it did not grow, 0 where a grown bound is at or below 0, else the
/// nearest threshold below the width past it, or that width, within int32 where it was.
fn widened_max(a: IntRange, hull: IntRange, high: Option<i64>) -> i64 {
    match hull.max {
        max if max == a.max => max,
        max if max <= 0 => 0,
        max => high
            .filter(|t| *t < width_past(max).saturating_sub(1))
            .unwrap_or_else(|| width_past(max).saturating_sub(1))
            .min(if max <= IntRange::FULL.max {
                IntRange::FULL.max
            } else {
                i64::MAX
            }),
    }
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
    /// The join of `self` and `other` at a back edge: a range widens to the program's thresholds (`widened`).
    pub(in crate::aot::residual) fn join(&self, other: &Self) -> Self {
        self.merged(other, widened)
    }

    /// The join of `self` and `other` with no bound rounded out (`IntRange::join`): where control arrives other than by
    /// a back edge, which `join` widens, so a range a comparison narrowed stays narrowed past the branch.
    pub(in crate::aot::residual) fn hull(&self, other: &Self) -> Self {
        self.merged(other, IntRange::join)
    }
    fn merged(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
            (Self::Unset, value) | (value, Self::Unset) => value.clone(),
            (left, right) if left == right => left.clone(),
            (left, right) => joined(left, right, widen).unwrap_or_else(|| unioned(left, right)),
        }
    }
}

/// The join of two kinds by their families, in the order the arms decide them (`merged`): an int32 or Number optional,
/// absent values, references, callables, arrays, strings, booleans, indices below a length, ranks, and the interval hulls.
/// `None` where none applies, and the kinds are a union (`unioned`).
fn joined(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    optional(left, right, widen)
        .or_else(|| number_optional(left, right))
        .or_else(|| absent_join(left, right))
        .or_else(|| reference_join(left, right))
        .or_else(|| callable_join(left, right))
        .or_else(|| array_join(left, right))
        .or_else(|| string_join(left, right))
        .or_else(|| bool_join(left, right))
        .or_else(|| below_join(left, right, widen))
        .or_else(|| rank_join(left, right, widen))
        .or_else(|| integer_hull(left, right, widen))
        .or_else(|| crate::aot::residual::reals::hull(left, right))
}

/// The join of two kinds `undefined` or `null`, or objects that may be either: one class's `null` or `undefined` object,
/// or a union that may be absent where two classes meet.
fn absent_join(left: &Val, right: &Val) -> Option<Val> {
    let both_absent = left.nullish() && right.nullish() && (left.undefined() || right.undefined());
    both_absent.then(|| match (left.class(), right.class()) {
        (Some(a), Some(b)) if a != b => crate::aot::residual::union::nullable(&[a], &[b], true),
        (a, b) => Val::Nullish(a.or(b)),
    })
}

/// The join of two objects of one class, or of one with `null` (a pointer that may be null, `Ref`).
fn reference_join(left: &Val, right: &Val) -> Option<Val> {
    match (left, right) {
        (Val::Null, object) | (object, Val::Null) if object.class().is_some() => {
            Some(Val::Ref(object.class().unwrap_or_default()))
        }
        _ if left.class().is_some() && left.class() == right.class() => {
            Some(Val::Ref(left.class().unwrap_or_default()))
        }
        _ => None,
    }
}

/// The join of two closures: a closure a later round finds keeps its record (`Bound`), a method read of a receiver a round
/// before its union joins into the union's method, and closures of two functions join as their set (`closures`).
fn callable_join(left: &Val, right: &Val) -> Option<Val> {
    match (left, right) {
        (Val::Closure(a), Val::Bound(b)) | (Val::Bound(b), Val::Closure(a)) if a == b => {
            Some(Val::Bound(*a))
        }
        // An `undefined` (or a maybe-`undefined` object) joins no method read: its call would not test the absence.
        (Val::Method(atom), other) | (other, Val::Method(atom))
            if other.closures().is_some()
                && !matches!(other, Val::Undefined | Val::Nullish(None)) =>
        {
            Some(Val::Method(*atom))
        }
        _ if left.closures().is_some() && right.closures().is_some() => {
            Some(closures(left, right))
        }
        _ => None,
    }
}

/// The join of two array kinds: a literal's site, or the growing arrays the sites of both reach (`Arrays`).
fn array_join(left: &Val, right: &Val) -> Option<Val> {
    let (Some(mut sites), Some(right_sites)) = (left.array_sites(), right.array_sites()) else {
        return None;
    };
    sites.extend(right_sites);
    sites.sort_unstable();
    sites.dedup();
    Some(match sites.as_slice() {
        [site] => Val::Array(site.0, site.1),
        _ => Val::Arrays(sites.into()),
    })
}

/// The join of two strings: concatenations of one shape stay one, their captures joined. Strings that differ otherwise,
/// or one the build does not hold whole, are one word, its pointer.
fn string_join(left: &Val, right: &Val) -> Option<Val> {
    if !(left.string() && right.string()) {
        return None;
    }
    Some(match (left, right) {
        (Val::Concat(a), Val::Concat(b)) if a.get().len() == b.get().len() => {
            match concat(&a.get(), &b.get()) {
                Val::Top => Val::Str,
                joined => joined,
            }
        }
        _ => Val::Str,
    })
}

/// The join of two booleans: a byte, 0 or 1, where the build knows them on different paths or not at all.
fn bool_join(left: &Val, right: &Val) -> Option<Val> {
    let boolean = |kind: &Val| matches!(kind, Val::Bool(_) | Val::Boolean);
    (boolean(left) && boolean(right)).then_some(Val::Boolean)
}

/// The join of two indices below one array's length: below that length, which is at most int32's largest.
fn below_join(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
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

/// The join of two int32-ranked kinds (`integers`).
fn rank_join(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    (left.rank() == Some(RANK_INT32) && right.rank() == Some(RANK_INT32))
        .then(|| integers(left, right, widen))
}

/// The join of kinds no family above holds: a union of two objects' classes, the wider rank of two numbers, a union that
/// may be `null` or `undefined` where objects of classes that differ may be absent, else `Top`.
fn unioned(left: &Val, right: &Val) -> Val {
    match (left.objects(), right.objects(), left.rank(), right.rank()) {
        (Some(a), Some(b), ..) => crate::aot::residual::union::union(&a, &b),
        (_, _, Some(a), Some(b)) => Val::of_rank(a.max(b)),
        _ => match (left.nullable_objects(), right.nullable_objects()) {
            (Some((a, x)), Some((b, y))) if !a.is_empty() || !b.is_empty() => {
                crate::aot::residual::union::nullable(&a, &b, x || y)
            }
            _ => Val::Top,
        },
    }
}

/// The join of two integer values one of which is an `Integer`: their hull, widened as the int32 joins are and then to
/// every integral binary64 (`integral::widened`), which bounds the chain of joins. `None` unless both are integers and
/// one is an `Integer`.
fn integer_hull(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    let integral = matches!(left, Val::Integer(_)) || matches!(right, Val::Integer(_));
    let (a, b) = (left.integer()?, right.integer()?);
    if !integral {
        return None;
    }
    Some(Val::Integer(crate::aot::residual::integral::widened(widen(a, b), a, b)))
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
        left.closures().unwrap_or((Ids::Empty, false)),
        right.closures().unwrap_or((Ids::Empty, false)),
    );
    let mut functions: Vec<u32> = a.iter().chain(b.iter()).copied().collect();
    functions.sort_unstable();
    functions.dedup();
    if functions.len() > MOST_CLOSURES {
        return Val::Top;
    }
    Val::Closures(functions.into(), a_null || b_null)
}
