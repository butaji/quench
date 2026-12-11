//! The ranges of `Val::Integer`, the integral binary64s with both infinities among them. A range bounds a Number's
//! saturating 64-bit conversion (`closed_code::integer_key`), which is monotone: a bound at `i64::MIN` or `i64::MAX`
//! stands for every Number past it, the infinity included, and every other bound is the integer itself.

use quench_runtime::typed_ir::IntRange;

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
