//! The operands a counted prepare's type facts prove small. Where they prove the window's counter, limit and step, the
//! row skips the exact operand check: the facts keep every operand inside the `i32` range the row boxes exactly.
use super::*;
use crate::staged::Stage;
use crate::staged::register_frame::Frame;
use crate::typed_ir::IntRange;

/// The largest magnitude of a loop bound whose type facts prove it small: the counter, limit and count stay well
/// inside the `i32` range the staged row boxes exactly.
const PROVEN_LIMIT: i64 = 1_i64 << 29;
/// The largest magnitude of a step whose type facts prove it small. A proven step is also nonzero.
const PROVEN_STEP: i64 = 1_i64 << 28;
const _: () = assert!(PROVEN_LIMIT + PROVEN_STEP <= i32::MAX as i64);

/// The integer range the frame's type facts give `register`, where it keeps them.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn int_range<S: Stage, F: Frame<S>>(frame: &F, register: Register) -> Option<IntRange> {
    frame.register_type(register)?.int_range()
}

/// Whether the frame's type facts prove the window's counter and limit within `PROVEN_LIMIT` and its step within
/// `PROVEN_STEP` and nonzero. Then the exact operand check cannot leave the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn proven_bounds<S: Stage, F: Frame<S>>(frame: &F, window: LoopWindow) -> bool {
    let within = |register, bound: i64| {
        int_range::<S, F>(frame, register)
            .is_some_and(|range| range.min >= -bound && range.max <= bound)
    };
    let nonzero_step =
        int_range::<S, F>(frame, window.step()).is_some_and(|range| range.min > 0 || range.max < 0);
    within(window.counter(), PROVEN_LIMIT)
        && within(window.limit(), PROVEN_LIMIT)
        && within(window.step(), PROVEN_STEP)
        && nonzero_step
}
