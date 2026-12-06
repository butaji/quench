//! Binary64 intervals (`Val::Real`) the residual derives from comparisons, constants and int32 ranges: a Number
//! narrowed on each edge of a comparison jump, the interval of an int32 range `+`, `-` or `*` a finite constant,
//! the int32 range a binary64 interval's ToInt32 lies in (its truncation, with no range test), and a product by a
//! factor that is exactly 1, which is its other factor.
use super::kinds::{self, Context, Val, RANK_INT32, RANK_NUMBER};
use super::ops;
use quench_runtime::bytecode::{Operand, Register, WideInstruction};
use quench_runtime::staged::{Domain, NumberOperation};
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::operations::NumberUnary;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise};

/// The open bounds a binary64's truncation is its ToInt32 within: a finite number strictly between them truncates to
/// an int32 (`staged::int32`'s exact range), so its truncation needs no range or exactness test.
const TRUNCATES_ABOVE: f64 = i32::MAX as f64 + 1.0;
const TRUNCATES_BELOW: f64 = i32::MIN as f64 - 1.0;

/// The endpoints and the NaN flag of a numeric kind: an integer's range, an interval's bounds, or a Number, which is
/// unbounded and may be NaN.
fn span(kind: &Val) -> Option<(f64, f64, bool)> {
    match kind {
        Val::Real(low, high, _, nan) => Some((*low, *high, *nan)),
        Val::Number => Some((f64::NEG_INFINITY, f64::INFINITY, true)),
        _ => kind.integer().map(|range| {
            let (low, high) = super::integral::bounds(range);
            (low, high, false)
        }),
    }
}

/// The bounds and flags of an interval, or of an int32 range taken as one (no `-0`, no NaN member).
fn interval(kind: &Val) -> Option<(f64, f64, bool, bool)> {
    match kind {
        Val::Real(low, high, zero, nan) => Some((*low, *high, *zero, *nan)),
        Val::Int(range) => Some((range.min as f64, range.max as f64, false, false)),
        _ => None,
    }
}

/// The join of an interval with an interval or an int32: their hull, a Number bounded by both, `-0` or NaN a member
/// where either holds one. `None` unless one side is an interval.
pub(super) fn hull(left: &Val, right: &Val) -> Option<Val> {
    if !matches!(left, Val::Real(..)) && !matches!(right, Val::Real(..)) {
        return None;
    }
    let ((a, b, z, n), (c, d, y, m)) = (interval(left)?, interval(right)?);
    Some(Val::Real(
        kinds::total_min(a, c),
        kinds::total_max(b, d),
        z || y,
        n || m,
    ))
}

/// `state` with each Number side of a comparison jump (`ops::bounded` decides it is one) narrowed to the interval its edge leaves it (`refine`). The
/// holding edge's relation is of non-NaN values, so each side is bounded by the other and is no NaN there. The failing
/// edge holds the complement, which is of non-NaN values only: a bound comes from the other side only where that side
/// may not be NaN, and NaN stays possible wherever it was.
pub(super) fn narrow(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Vec<Val> {
    let mut state = state.to_vec();
    let Some((low, high, _)) = ops::relation(instruction, taken) else {
        return state;
    };
    for (side, other, side_is_low) in [(low, high, true), (high, low, false)] {
        let Some(refined) = refine(cx, &state, (side, other), (side_is_low, taken)) else {
            continue;
        };
        if let Some(register) = side.register_index() {
            ops::set_narrowed(cx, pc, &mut state, register, refined);
        }
    }
    state
}

/// The kind `side` takes on the edge: its interval cut by the endpoint `other` gives where the relation holds
/// (`side_is_low`: the side is at most the other's high end; else at least its low end). `None` where `side` is no
/// Number, the other side is no numeric kind, or its endpoint is not valid on this edge (`taken` with the other side
/// possibly NaN), or the cut is empty.
fn refine(
    cx: &Context<'_>,
    state: &[Val],
    (side, other): (Operand, Operand),
    (side_is_low, taken): (bool, bool),
) -> Option<Val> {
    let kind = kinds::operand(cx, state, side).ok()?;
    if !matches!(kind, Val::Number | Val::Real(..)) {
        return None;
    }
    let (low, high, nan) = span(&kind)?;
    let (other_low, other_high, other_nan) = span(&kinds::operand(cx, state, other).ok()?)?;
    if taken && other_nan {
        return None;
    }
    let (low, high) = if side_is_low {
        (low, high.min(other_high))
    } else {
        (low.max(other_low), high)
    };
    if low > high {
        return None;
    }
    let zero = !matches!(kind, Val::Real(_, _, false, _));
    let nan = taken && nan;
    Some(
        if low == f64::NEG_INFINITY && high == f64::INFINITY && nan {
            Val::Number
        } else {
            Val::Real(low, high, zero, nan)
        },
    )
}

/// The interval an int32 range `+`, `-` or `*` a finite constant defines (`Val::Real`): each endpoint is the exact
/// operation on the range's end (a monotone map of it), so the two ends bound every result. `None` for another
/// operator, or operands that are not an integer and a constant.
pub(super) fn scaled(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let (range, constant, reversed) = match constants {
        [None, Some(constant)] => (left.integer()?, constant, false),
        [Some(constant), None] => (right.integer()?, constant, true),
        _ => return None,
    };
    if !constant.is_finite() {
        return None;
    }
    let (min, max) = super::integral::bounds(range);
    let (a, b) = (
        scaled_end(operation, reversed, constant, min)?,
        scaled_end(operation, reversed, constant, max)?,
    );
    if a.is_nan() || b.is_nan() {
        return None;
    }
    let (low, high) = (a.min(b), a.max(b));
    Some(Val::Real(low, high, low <= 0.0 && high >= 0.0, false))
}

/// The binary64 end `x` of an int32 range maps to under `operation` with the finite `constant` (on its right, or its
/// left where `reversed`); `None` for another operator.
fn scaled_end(operation: NumberArithmetic, reversed: bool, constant: f64, x: f64) -> Option<f64> {
    match (operation, reversed) {
        (NumberArithmetic::Add, _) => Some(x + constant),
        (NumberArithmetic::Subtract, false) => Some(x - constant),
        (NumberArithmetic::Subtract, true) => Some(constant - x),
        (NumberArithmetic::Multiply, _) => Some(x * constant),
        _ => None,
    }
}

/// A product with a factor that is exactly 1 (a constant, or a kind that holds 1 alone: a parameter of a copy a site
/// passed 1, `kinds::constant_splits`) is its other factor, NaN and `-0` included: the identity row `+x` of that
/// factor in its own domain, of its kind. `None` for any other operation.
pub(super) fn unit_factor(
    (operation, destination): (NumberArithmetic, Register),
    operands: [Operand; 2],
    kinds: [&Val; 2],
    constants: [Option<f64>; 2],
) -> Option<(NumberOperation, Val)> {
    let one = |at: usize| {
        constants[at] == Some(1.0)
            || matches!(kinds[at], Val::Int(range) if range.min == 1 && range.max == 1)
            || matches!(kinds[at], Val::Real(low, high, false, false) if *low == 1.0 && *high == 1.0)
    };
    if operation != NumberArithmetic::Multiply {
        return None;
    }
    let other = [1, 0].into_iter().find(|at| one(1 - at))?;
    let domain = match kinds[other].rank()? {
        RANK_INT32 => Domain::Int32,
        RANK_NUMBER => Domain::Float64,
        _ => return None,
    };
    let source = operands[other];
    let identity = NumberOperation::Unary(quench_runtime::staged::numeric::UnaryOperation {
        destination,
        source,
        operation: NumberUnary::Plus,
        domain,
    });
    Some((identity, *kinds[other]))
}

/// The int32 range ToInt32 of a kind lies in: an int32's own range, or the truncations of a binary64 interval's ends
/// where both ends lie strictly within `TRUNCATES_BELOW..TRUNCATES_ABOVE` (truncation is monotone, so its ends bound
/// it; ToInt32 is the truncation there). A NaN member converts to 0, which joins the range. `None` otherwise.
pub(super) fn int32_range(kind: &Val) -> Option<IntRange> {
    match kind {
        Val::Int(range) | Val::Below(_, range) => Some(*range),
        Val::Real(low, high, _, nan) if *low > TRUNCATES_BELOW && *high < TRUNCATES_ABOVE => {
            let range = IntRange::bounds(low.trunc() as i64, high.trunc() as i64)?;
            Some(if *nan {
                range.join(IntRange::singleton(0))
            } else {
                range
            })
        }
        _ => None,
    }
}

/// Whether a binary64 operand's ToInt32 is its truncation alone: an interval `int32_range` bounds, so the row converts it
/// with no range or exactness test (`staged::int32::truncated_int32`).
pub(super) fn truncates(kind: &Val) -> bool {
    int32_range(kind).is_some()
}

/// The int32 range `x | 0` (or `0 | x`) defines for a binary64 interval `x`: its ToInt32, which `int32_range` bounds.
/// `None` for another operator or operands; an int32 `x` keeps the bitwise row's own range (`ops::bitwise`), which
/// settles across recursion where the operand's range would grow by a round each.
pub(super) fn bitwise_range(
    operation: NumberBitwise,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    if operation != NumberBitwise::Or {
        return None;
    }
    let other = match constants {
        [Some(zero), None] if zero == 0.0 => right,
        [None, Some(zero)] if zero == 0.0 => left,
        _ => return None,
    };
    match other {
        Val::Real(..) => int32_range(other).map(Val::Int),
        _ => None,
    }
}
