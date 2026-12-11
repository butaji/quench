//! The Numbers a Math row of binary64 words answers: `FloatUnary` and `Math.max`/`Math.min` on
//! `Reals`. Each operation is monotone on the real line (`abs` on either side of zero), so the
//! interpreter's own operation at the interval's bounds bounds the result; the IEEE members an
//! interval cannot say (`-0`, NaN) follow each operation's definition.

use super::super::math::{FloatUnary, float_unary};
use crate::typed_ir::Reals;

/// The Numbers `operation` answers on a Number of `reals`, where an interval says them: every
/// `FloatUnary` but `Fround` and `Sign`, whose results stay every word.
/// The lowest member `Math.round` takes to `-0`: it rounds half up, so `[-0.5, 0)` lands on `-0`.
const ROUND_TO_NEGATIVE_ZERO_FROM: f64 = -0.5;

pub(super) fn unary(operation: FloatUnary, reals: Reals) -> Option<Reals> {
    let negative_zero = match operation {
        FloatUnary::Abs => return Some(absolute(reals)),
        FloatUnary::Sqrt => return Some(square_root(reals)),
        FloatUnary::Fround | FloatUnary::Sign => return None,
        // `ceil` and `trunc` answer `-0` for a member in `(-1, 0)`, `round` for one in `[-0.5, 0)`.
        FloatUnary::Ceil | FloatUnary::Trunc => reals.low < 0.0 && reals.high > -1.0,
        FloatUnary::Round => reals.low < 0.0 && reals.high >= ROUND_TO_NEGATIVE_ZERO_FROM,
        FloatUnary::Floor => false,
    };
    let round = |bound: f64| float_unary(operation, bound) + 0.0;
    Some(Reals {
        low: round(reals.low),
        high: round(reals.high),
        negative_zero: reals.negative_zero || negative_zero,
        nan: reals.nan,
        integral: true,
    })
}

/// `Math.sqrt`: NaN for a negative member, `-0` for `-0`, increasing on the rest.
fn square_root(reals: Reals) -> Reals {
    let (low, high) = match reals.high < 0.0 {
        true => (f64::INFINITY, f64::NEG_INFINITY),
        false => (reals.low.max(0.0).sqrt(), reals.high.sqrt()),
    };
    Reals {
        low,
        high,
        nan: reals.nan || reals.low < 0.0,
        integral: false,
        ..reals
    }
}

/// `Math.abs`: the magnitudes, from zero (where the interval holds it) or the bound nearest zero,
/// to the farthest bound.
fn absolute(reals: Reals) -> Reals {
    let reals = with_zero(reals);
    let near = match reals.low <= 0.0 && reals.high >= 0.0 {
        true => 0.0,
        false => reals.low.abs().min(reals.high.abs()),
    };
    match reals.low > reals.high {
        true => Reals {
            negative_zero: false,
            ..reals
        },
        false => Reals {
            low: near,
            high: reals.low.abs().max(reals.high.abs()),
            negative_zero: false,
            ..reals
        },
    }
}

/// `Math.max` (`maximum`) or `Math.min` of Numbers of `a` and `b`: NaN where either may be, the
/// pointwise extreme of their intervals (a `-0` member taken as zero), `-0` where either holds it.
pub(super) fn extreme(maximum: bool, a: Reals, b: Reals) -> Reals {
    let (a, b) = (with_zero(a), with_zero(b));
    let pick = |x: f64, y: f64| if maximum { x.max(y) } else { x.min(y) };
    let numbers = a.low <= a.high && b.low <= b.high;
    Reals {
        low: if numbers {
            pick(a.low, b.low)
        } else {
            f64::INFINITY
        },
        high: if numbers {
            pick(a.high, b.high)
        } else {
            f64::NEG_INFINITY
        },
        negative_zero: numbers && (a.negative_zero || b.negative_zero),
        nan: a.nan || b.nan,
        integral: a.integral && b.integral,
    }
}

/// `reals` with zero in its interval where `-0` is a member, so its bounds cover every non-NaN one.
fn with_zero(reals: Reals) -> Reals {
    match reals.negative_zero {
        true => Reals {
            low: reals.low.min(0.0),
            high: reals.high.max(0.0),
            ..reals
        },
        false => reals,
    }
}
