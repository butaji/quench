//! The ranges of `Val::Integer`, the integral binary64s with both infinities among them. A range bounds a Number's
//! saturating 64-bit conversion (`closed_code::integer_key`), which is monotone: a bound at `i64::MIN` or `i64::MAX`
//! stands for every Number past it, the infinity included, and every other bound is the integer itself. An integer
//! `+`, `-` or `*` of Integers rounds to an Integer or overflows to an infinity, so it stays one unless it may be NaN.

use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::operations::NumberArithmetic;

/// The widest `Integer`: every integral binary64 and both infinities.
pub(super) const INTEGRAL: IntRange = IntRange {
    min: i64::MIN,
    max: i64::MAX,
};

/// The binary64 bounds of an `Integer` range: a saturated bound is its infinity. A bound that is no binary64 rounds to
/// one past which no member lies, since every member is a binary64.
pub(super) fn bounds(range: IntRange) -> (f64, f64) {
    let bound = |bound: i64| match bound {
        i64::MIN => f64::NEG_INFINITY,
        i64::MAX => f64::INFINITY,
        bound => bound as f64,
    };
    (bound(range.min), bound(range.max))
}

/// The `Integer` range of the binary64 `+`, `-` or `*` of Integers in `a` and `b`: each operation rounds monotonically
/// in each operand (antitone in a subtrahend, by sign in a factor), so the box's corners bound every result, and the
/// saturating conversion of a corner bounds the result's. `None` for another operator or where the result may be NaN:
/// `∞ - ∞` lies at a corner, `0 × ∞` wherever a factor may be 0 and the other infinite.
pub(super) fn arithmetic(
    operation: NumberArithmetic,
    a: IntRange,
    b: IntRange,
) -> Option<IntRange> {
    let apply = binary64_operation(operation)?;
    if matches!(operation, NumberArithmetic::Multiply) && may_multiply_zero_by_infinity(a, b) {
        return None;
    }
    let ((a0, a1), (b0, b1)) = (bounds(a), bounds(b));
    let corners = [apply(a0, b0), apply(a0, b1), apply(a1, b0), apply(a1, b1)];
    if corners.iter().any(|corner| corner.is_nan()) {
        return None;
    }
    let low = corners.iter().copied().fold(f64::INFINITY, f64::min);
    let high = corners.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some(IntRange {
        min: low as i64,
        max: high as i64,
    })
}

/// The binary64 operation `operation` applies, for the operators `arithmetic` takes.
fn binary64_operation(operation: NumberArithmetic) -> Option<fn(f64, f64) -> f64> {
    let apply: fn(f64, f64) -> f64 = match operation {
        NumberArithmetic::Add => |x, y| x + y,
        NumberArithmetic::Subtract => |x, y| x - y,
        NumberArithmetic::Multiply => |x, y| x * y,
        _ => return None,
    };
    Some(apply)
}

/// Whether a product of Integers in `a` and `b` may be `0 × ∞`: a factor that may be 0 where the other may be infinite.
fn may_multiply_zero_by_infinity(a: IntRange, b: IntRange) -> bool {
    let zero = IntRange::singleton(0);
    let infinite = |(low, high): (f64, f64)| low.is_infinite() || high.is_infinite();
    let ((a0, a1), (b0, b1)) = (bounds(a), bounds(b));
    (a.contains(zero) && infinite((b0, b1))) || (b.contains(zero) && infinite((a0, a1)))
}

/// A widened join of `Integer` ranges `a` and `b`: each bound of `widened` that holds the join's, else saturated.
/// Widening opens a bound to int32's, then to `IntRange::WORD`'s, then here, so a chain of joins is finite.
pub(super) fn widened(widened: IntRange, a: IntRange, b: IntRange) -> IntRange {
    let join = a.join(b);
    IntRange {
        min: if widened.min <= join.min {
            widened.min
        } else {
            INTEGRAL.min
        },
        max: if widened.max >= join.max {
            widened.max
        } else {
            INTEGRAL.max
        },
    }
}

/// The bound a member strictly below (`gap` 1) or at most (`gap` 0) an `Integer` whose range's maximum is `max` has:
/// below a saturated bound a member may still be saturated. Mirrored by `above`.
pub(super) fn below(max: i64, gap: i64) -> i64 {
    if max == i64::MAX {
        max
    } else {
        max.saturating_sub(gap)
    }
}

/// The bound a member strictly above (`gap` 1) or at least (`gap` 0) an `Integer` whose range's minimum is `min` has.
pub(super) fn above(min: i64, gap: i64) -> i64 {
    if min == i64::MIN {
        min
    } else {
        min.saturating_add(gap)
    }
}
