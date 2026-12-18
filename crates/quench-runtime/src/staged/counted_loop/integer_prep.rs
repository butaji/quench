//! Integer-range specialization of `CountedLoopPrep` (`integer_prepare`) over a tagged loop window.

use super::*;

/// `CountedLoopPrep`'s integer arm alone, over a frame that keeps the window tagged (`Frame::tagged_number_fact`):
/// the step `prepare` takes for an integer loop whose operands and remaining count fit in `i32`. `Unresolved` where
/// any operand or the count leaves `i32`, which the interpreter's own preparation handles.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn integer_prepare<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Step<S::Word, F::Control> {
    let Some(([remaining_bits, mode_bits], fact, skip)) = integer_prep_step(stage, frame, window)
    else {
        return Step::Unresolved;
    };
    Row::write(window.remaining(), remaining_bits, fact)
        .seq(Row::write(window.mode(), mode_bits, fact))
        .branch(stage, frame, skip)
}

/// Unboxed integer `CountedLoopPrep` step when `frame.tagged_number_fact()` is `None` and
/// `counter`, `limit`, and `step` are all held `i32` operands.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn unboxed_integer_prepare<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Option<Step<S::Word, F::Control>> {
    let mut held = |r| frame.held_int(stage, Operand::register(r)).map(super::super::Int32::word);
    let ints = [held(window.counter())?, held(window.limit())?, held(window.step())?];
    let ([remaining_word, mode_word], fact, skip) = integer_prep_from_ints(stage, frame, ints)?;
    Some(
        Row::write(window.remaining(), remaining_word, fact)
            .seq(Row::write(window.mode(), mode_word, fact))
            .branch(stage, frame, skip),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_prep_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    frame.tagged_number_fact()?;
    let miss = frame.miss();
    let mut int = |r| frame.int_register(stage, r, miss).map(super::super::Int32::word);
    let ints = [int(window.counter())?, int(window.limit())?, int(window.step())?];
    integer_prep_from_ints(stage, frame, ints)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_prep_from_ints<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [counter, bound, step]: [S::Word; 3],
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    let miss = frame.miss();
    let zero_step = stage.i32_is_zero(step);
    stage.guard_false(zero_step, miss)?;
    let step_negative = stage.i32_is_negative(step);
    let step_positive = stage.not(step_negative);
    let past = stage.relation(NumberRelation::GreaterThan, Domain::Int32, counter, bound);
    let before = stage.relation(NumberRelation::LessThan, Domain::Int32, counter, bound);
    let up_skip = stage.both(step_positive, past);
    let down_skip = stage.both(step_negative, before);
    let skip = stage.either(up_skip, down_skip);
    let count = integer_prep_count(stage, miss, [counter, bound, step], (step_negative, skip))?;
    let skip_mode = stage.i32_constant(MODE_SKIP as i32);
    let rem_mode = stage.i32_constant(MODE_REM as i32);
    let mode = stage.select(skip, skip_mode, rem_mode);
    let remaining_word = frame.int_result(stage, count);
    let mode_word = frame.int_result(stage, mode);
    Some(([remaining_word, mode_word], frame.int_fact(), skip))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_prep_count<S: NumericStage>(
    stage: &mut S,
    miss: S::Miss,
    [counter, bound, step]: [S::Word; 3],
    (step_negative, skip): (S::Cond, S::Cond),
) -> Option<S::Word> {
    let zero = stage.i32_constant(0);
    let forward = stage.int_wrapping(NumberArithmetic::Subtract, bound, counter);
    let backward = stage.int_wrapping(NumberArithmetic::Subtract, counter, bound);
    let span = stage.select(step_negative, backward, forward);
    let distance = stage.select(skip, zero, span);
    let negated_step = stage.int_wrapping(NumberArithmetic::Subtract, zero, step);
    let stride = stage.select(step_negative, negated_step, step);
    let distance_f64 = stage.u32_to_f64(distance);
    let stride_f64 = stage.u32_to_f64(stride);
    let quotient = stage.float_arithmetic(NumberArithmetic::Divide, distance_f64, stride_f64);
    let count = stage.to_int32(quotient, miss)?;
    let negative = stage.i32_is_negative(count);
    stage.guard_false(negative, miss)?;
    Some(count)
}
