//! Lua's `forlimit` for an integer loop as value steps. A limit the facts do not bound takes no guard: it clamps into
//! the window the row's words hold exactly, so the prepare row is total over every Number limit.
use super::*;

/// The edge a limit clamps to: the largest `i32` below `I32_BOUND`, so the counter and the count the row boxes stay in
/// the `i32` range.
const WINDOW_EDGE: f64 = I32_BOUND - 1.0;

/// The limit an integer loop runs to, as value steps. A limit past either edge clamps to it; a NaN clamps low, which
/// skips an ascending loop and runs a descending one to the low edge, as Lua does. A limit that is not an integer
/// rounds toward the loop's run: down when it steps up, up when it steps down. A float loop keeps its limit.
pub(super) fn saturate<S: NumericStage>(
    stage: &mut S,
    counted: S::Cond,
    step_positive: S::Cond,
    bound: S::Word,
) -> S::Word {
    let high = stage.f64_constant(WINDOW_EDGE);
    let low = stage.f64_constant(-WINDOW_EDGE);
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
