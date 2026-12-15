//! The operands of a bounded integer loop. Only admission reads tags or
//! checks ranges. A successful edge gives the row a direction and proves
//! that even the final increment fits in the counter.
use super::*;
use crate::staged::{ArithFrame, Int32, IntOf};
use crate::staged::steps::{Row, seq};

struct Advance<W>(Int32<W>);
struct Within<W, const ASCENDING: bool>(Int32<W>);

impl<S: NumericStage> Row<S> for Advance<S::Word> {
    type Input = IntOf<S>;
    type Output = IntOf<S>;
    type Effects = ();

    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    fn run(&self, stage: &mut S, current: IntOf<S>, _: &mut ()) -> IntOf<S> {
        current.add(stage, self.0)
    }
}

impl<S: NumericStage, const UP: bool> Row<S> for Within<S::Word, UP> {
    type Input = IntOf<S>;
    type Output = (IntOf<S>, S::Cond);
    type Effects = ();

    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    fn run(&self, stage: &mut S, next: IntOf<S>, _: &mut ()) -> Self::Output {
        let direction = if UP {
            NumberRelation::LessEqual
        } else {
            NumberRelation::GreaterEqual
        };
        (
            next,
            stage.relation(direction, Domain::Int32, next.word(), self.0.word()),
        )
    }
}

struct Counter<W> {
    current: Int32<W>,
    remaining: Option<Int32<W>>,
}

/// A resumable window also carries the count used by the general row.
/// Acquire every operand before committing any writes.
#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
fn counter<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Option<Counter<S::Word>> {
    let current = frame.available_int(stage, Operand::register(window.counter()))?;
    let remaining = if frame.tagged_number_fact().is_some() {
        let mode = frame.available_int(stage, Operand::register(window.mode()))?;
        let counted = stage.eq_imm(mode.word(), MODE_REM as u64);
        if !stage.known(counted)? {
            return None;
        }
        Some(frame.available_int(stage, Operand::register(window.remaining()))?)
    } else {
        None
    };
    Some(Counter { current, remaining })
}

#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
pub(super) fn integer_window<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    phase: LoopPhase,
    window: LoopWindow,
) -> Option<Step<S::Word, F::Control>> {
    let counter = counter(stage, frame, window)?;
    let limit = frame.available_int(stage, Operand::register(window.limit()))?;
    let stride = frame.available_int(stage, Operand::register(window.step()))?;
    let (next, within) = bounded(stage, phase, counter.current, limit, stride)?;
    refine_counter::<S, F>(frame, phase, window);
    if let LoopPhase::Step { register } = phase {
        if let Some(count) = counter.remaining {
            decrement(stage, frame, window.remaining(), count);
        }
        let value = frame.int_result(stage, next.word());
        frame.write(stage, window.counter(), value, frame.int_fact());
        frame.write(stage, register, value, frame.int_fact());
    }
    let taken = if matches!(phase, LoopPhase::Prep { .. }) {
        stage.not(within)
    } else {
        within
    };
    if counter.remaining.is_some() {
        return Some(Step::Control(frame.branch(stage, taken)));
    }
    Some(match stage.known(taken) {
        Some(false) => Step::Value(next.word()),
        Some(true) => Step::Control(frame.jump(stage)),
        None => Step::Control(frame.branch(stage, taken)),
    })
}

#[inline(always)]
fn bounded<S: NumericStage>(
    stage: &mut S,
    phase: LoopPhase,
    current: IntOf<S>,
    limit: IntOf<S>,
    stride: IntOf<S>,
) -> Option<(IntOf<S>, S::Cond)> {
    let (_, overflow) = stage.int_arithmetic(NumberArithmetic::Add, limit.word(), stride.word());
    if stage.known(overflow)? {
        return None;
    }
    let zero = stage.i32_constant(0);
    let up = stage.relation(
        NumberRelation::GreaterThan,
        Domain::Int32,
        stride.word(),
        zero,
    );
    let down = stage.relation(NumberRelation::LessThan, Domain::Int32, stride.word(), zero);
    if stage.known(up)? {
        Some(evaluate(
            stage,
            phase,
            current,
            stride,
            Within::<_, true>(limit),
        ))
    } else if stage.known(down)? {
        Some(evaluate(
            stage,
            phase,
            current,
            stride,
            Within::<_, false>(limit),
        ))
    } else {
        None
    }
}

#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
fn evaluate<S: NumericStage, const UP: bool>(
    stage: &mut S,
    phase: LoopPhase,
    current: IntOf<S>,
    stride: IntOf<S>,
    test: Within<S::Word, UP>,
) -> (IntOf<S>, S::Cond) {
    match phase {
        LoopPhase::Prep { .. } => test.run(stage, current, &mut ()),
        LoopPhase::Step { .. } => seq(Advance(stride), test).run(stage, current, &mut ()),
    }
}

#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
fn decrement<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    count: IntOf<S>,
) {
    let one = stage.i32_constant(1);
    let left = stage.int_wrapping(NumberArithmetic::Subtract, count.word(), one);
    let value = frame.int_result(stage, left);
    frame.write(stage, register, value, frame.int_fact());
}

#[cfg(all(test, not(stencil_build)))]
mod tests {
    use super::*;
    use crate::staged::{Concrete, Stage, abstract_stage::Abstract};

    fn observe<S: NumericStage, const UP: bool>(
        stage: &mut S,
        initial: i32,
        step: i32,
        stop: i32,
    ) -> (S::Word, S::Cond)
    where
        S::Word: PartialEq,
        S::Cond: PartialEq,
    {
        let current = Int32::constant(stage, initial);
        let stride = Int32::constant(stage, step);
        let limit = Int32::constant(stage, stop);
        let advance = Advance(stride);
        let test = Within::<_, UP>(limit);
        let next = advance.run(stage, current, &mut ());
        let separate = test.run(stage, next, &mut ());
        let composed = seq(advance, test).run(stage, current, &mut ());
        assert!(separate.0.word() == composed.0.word());
        assert!(separate.1 == composed.1);
        (composed.0.word(), composed.1)
    }

    fn check<const UP: bool>(initial: i32, step: i32, stop: i32) {
        let mut concrete = Concrete::new();
        let mut facts = Abstract::default();
        let (value, taken) = observe::<_, UP>(&mut concrete, initial, step, stop);
        let (word, branch) = observe::<_, UP>(&mut facts, initial, step, stop);
        assert_eq!(word.word.as_constant(), Some(value));
        assert_eq!(facts.known(branch), Some(taken));
        assert_eq!(value as i32, initial + step);
        assert_eq!(
            taken,
            if UP {
                initial + step <= stop
            } else {
                initial + step >= stop
            }
        );
    }

    #[test]
    fn composition_preserves_the_counter_and_edge() {
        for i in -12..=12 {
            check::<true>(i, 3, 12);
            check::<false>(i, -3, -12);
        }
    }

    #[test]
    fn admission_rejects_zero_stride_and_an_overflowing_last_increment() {
        let mut stage = Concrete::new();
        for (end, stride) in [(0, 0), (i32::MAX, 1), (i32::MIN, -1)] {
            let bound = Int32::constant(&mut stage, end);
            let step = Int32::constant(&mut stage, stride);
            assert!(bounded(&mut stage, LoopPhase::Step { register: Register::from_raw(0) }, bound, bound, step).is_none());
        }
    }
}
