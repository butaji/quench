//! Integer-range specialization of `CountedLoopStep` for tagged and unboxed windows.

use super::*;

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    if frame.tagged_number_fact().is_none() {
        unboxed_integer_step(stage, frame, window)
    } else {
        integer_step(stage, frame, window, Check::Known)
    }
}

/// `CountedLoopStep`'s integer arm alone, over a frame that keeps the window tagged (`Frame::tagged_number_fact`):
/// the step `advance` takes for a counted integer window. `Unresolved` where the window counts no integers (a float
/// loop, a count past the `i32` range), which the interpreter's own step makes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn integer_advance<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    window: LoopWindow,
) -> Step<S::Word, F::Control> {
    let Some(([next_bits, left_bits], fact, cont)) = integer_step(stage, frame, window, Check::Guarded) else {
        return Step::Unresolved;
    };
    advance_effects(window, register, [next_bits, left_bits], fact).branch(stage, frame, cont)
}

/// How the integer arm takes its conditions: `Known` where a number arm follows it (a condition the stage cannot
/// decide hands the step to that arm), `Guarded` where it runs alone (the condition guards, and a miss leaves).
#[derive(Clone, Copy)]
enum Check {
    Known,
    Guarded,
}

impl Check {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn holds<S: NumericStage>(self, stage: &mut S, cond: S::Cond, miss: S::Miss) -> Option<()> {
        match self {
            Self::Known => stage.known(cond)?.then_some(()),
            Self::Guarded => stage.guard(cond, miss),
        }
    }
}

/// Unboxed integer `CountedLoopStep` for frames keeping numbers in raw `i32` variables.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unboxed_integer_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    let mut held = |r| frame.held_int(stage, Operand::register(r)).map(crate::staged::Int32::word);
    let counter = held(window.counter())?;
    let step = held(window.step())?;
    let remaining = held(window.remaining())?;
    let mode = held(window.mode())?;
    let rem = stage.i32_constant(MODE_REM as i32);
    let counted = stage.relation(NumberRelation::Equal, Domain::Int32, mode, rem);
    stage.guard(counted, frame.miss())?;
    integer_countdown(stage, frame, Check::Guarded, [counter, step, remaining])
}

/// The prepared count already incorporates the bound. When the frame holds
/// tagged integers, only an addition and a countdown remain. If either result
/// needs a wider representation, leave the window untouched for number_step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
    check: Check,
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    frame.tagged_number_fact()?;
    let miss = frame.miss();
    let mode = frame.tagged(stage, window.mode());
    let rem = stage.i32_constant(MODE_REM as i32);
    let tag = frame.int_result(stage, rem);
    let counted = stage.eq(mode, tag);
    check.holds(stage, counted, miss)?;
    let mut int = |r| frame.int_register(stage, r, miss).map(crate::staged::Int32::word);
    let counter = int(window.counter())?;
    let step = int(window.step())?;
    let remaining = int(window.remaining())?;
    integer_countdown(stage, frame, check, [counter, step, remaining])
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_countdown<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    check: Check,
    [counter, step, remaining]: [S::Word; 3],
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    let miss = frame.miss();
    // Prove the countdown before advancing. The checked add then supplies
    // both its overflow edge and its result, with no intervening test.
    // Neither failure has committed a write to the loop window.
    let negative = stage.i32_is_negative(remaining);
    let non_negative = stage.not(negative);
    check.holds(stage, non_negative, miss)?;
    let (next, overflow) = stage.int_arithmetic(NumberArithmetic::Add, counter, step);
    let ok = stage.not(overflow);
    check.holds(stage, ok, miss)?;
    let one = stage.i32_constant(1);
    let left = stage.int_wrapping(NumberArithmetic::Subtract, remaining, one);
    let done = stage.i32_is_zero(remaining);
    let words = [frame.int_result(stage, next), frame.int_result(stage, left)];
    Some((words, frame.int_fact(), stage.not(done)))
}
