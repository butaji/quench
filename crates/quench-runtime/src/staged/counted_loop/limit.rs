//! Lua's `forlimit` for an integer loop as value steps. A limit past the integer range clamps to its edge, `2^63`
//! (Lua's `maxinteger` and `mininteger` are the integers either side of it), so the prepare row takes no guard on
//! the limit's magnitude. `exact_count` leaves the row only where the count it would take is not exact in binary64.
use super::*;

/// The edge a limit clamps to: `2^63`, the binary64 of the integer range's edge. A limit past either edge clamps to
/// it, which the loop's skip test then reads as Lua's: a loop that starts past the clamped edge skips, and one that
/// runs toward it runs to the edge.
const EDGE: f64 = 9_223_372_036_854_775_808.0;

/// The magnitude below which an integer loop's count is exact in binary64 for a step that is not a unit. Below `2^52`
/// the distance to the limit stays under `2^53`, where the count's floor division by the step is exact, and the
/// counter stays exact too. A unit step needs no such bound: its count and counter pass `2^53` only after `2^53`
/// iterations, which no run completes.
const EXACT: f64 = 4_503_599_627_370_496.0;

/// The limit an integer loop runs to, as value steps. A limit past either edge clamps to it; a NaN clamps low, which
/// skips an ascending loop and runs a descending one to the low edge, as Lua does. A limit that is not an integer
/// rounds toward the loop's run: down when it steps up, up when it steps down. A float loop keeps its limit.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn saturate<S: NumericStage>(
    stage: &mut S,
    counted: S::Cond,
    step_positive: S::Cond,
    bound: S::Word,
) -> S::Word {
    let high = stage.f64_constant(EDGE);
    let low = stage.f64_constant(-EDGE);
    let above = stage.relation(NumberRelation::GreaterThan, Domain::Float64, bound, high);
    let below = stage.relation(NumberRelation::LessThan, Domain::Float64, bound, low);
    let equal = stage.float_eq(bound, bound);
    let nan = stage.not(equal);
    let edged = stage.select(above, high, bound);
    let edged = stage.select(below, low, edged);
    let clamped = stage.select(nan, low, edged);
    let floor = stage.float_unary(FloatUnary::Floor, clamped);
    let ceil = stage.float_unary(FloatUnary::Ceil, clamped);
    let rounded = stage.select(step_positive, floor, ceil);
    stage.select(counted, rounded, bound)
}

/// Leaves the row (to the VM's exact path) where an integer loop with a step other than `+-1` has a limit whose
/// magnitude is not below `EXACT`, a NaN included. Such a count can leave binary64's exact range within a run that
/// finishes, so the row would count it wrongly. A unit step cannot: it needs `2^52` iterations to reach there, so its
/// count and counter stay exact over every run that can finish. A float loop, and a proven small limit, never trip it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn exact_count<S: NumericStage>(
    stage: &mut S,
    miss: S::Miss,
    counted: S::Cond,
    bound: S::Word,
    step: S::Word,
) -> Option<()> {
    let edge = stage.f64_constant(EXACT);
    let magnitude = stage.float_unary(FloatUnary::Abs, bound);
    let within = stage.relation(NumberRelation::LessThan, Domain::Float64, magnitude, edge);
    let beyond = stage.not(within);
    let one = stage.f64_constant(1.0);
    let step_magnitude = stage.float_unary(FloatUnary::Abs, step);
    let unit = stage.float_eq(step_magnitude, one);
    let coarse = stage.not(unit);
    let wide = stage.both(beyond, coarse);
    let integer_wide = stage.both(counted, wide);
    stage.guard_false(integer_wide, miss)
}
