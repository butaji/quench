//! The counted numeric `for` loop as two staged rows (`Operation::CountedLoop`, `Op::CountedLoopPrep` and
//! `Op::CountedLoopStep`), the one definition of Lua 5.4's numeric `for` preparation and step over `Stage`.
//!
//! The window holds five Lua numbers from its base: the counter, the limit, the step, the remaining count and the
//! mode. A loop of two integers counts its iterations (`MODE_REM`: the count excludes the first iteration); a loop
//! of any other numbers compares its counter with the limit in the direction of the step (`MODE_ASC`, `MODE_DESC`).
//! Each window operand is read as a Number (`NumericFrame::number_operand`), so a string or any other value leaves
//! the row to the VM's exact path (`vm::counted_loop`), which raises Lua's errors. So does a zero step, a NaN counter
//! or step, and a counter or step at or past `I32_BOUND`: the VM's general path runs every loop Lua's integer
//! arithmetic makes exact, with an unsigned count of any size, and the row's boxed words are exact only inside the
//! `i32` range. A limit takes no guard: `limit::saturate` clamps it into that range, as Lua's `forlimit` does.
//! A prepare whose operands the frame's type facts prove small integers skips that operand check.

use crate::staged::ArenaStage;
use super::math::FloatUnary;
use super::register_frame::{Effects, Frame, Row};
use super::value::{Kind, is_kind};
use super::{Domain, NumericFrame, NumericStage, Stage, Step};
pub(crate) use crate::bytecode::LoopWindow;
#[cfg(not(stencil_build))]
use crate::bytecode::{Op, WideInstruction};
use crate::bytecode::{Operand, Register};
use crate::typed_ir::IntRange;
use crate::vm::operations::{NumberArithmetic, NumberRelation};

/// Only the step writes a visible register.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoopPhase {
    /// `CountedLoopPrep`: prepares the window and skips the loop where it runs no iteration.
    Prep,
    /// `CountedLoopStep`: advances the counter at the end of the body and continues at the head.
    Step { register: Register },
}

/// The mode of a loop that runs no iteration: the window's mode register holds this where the loop skips.
pub const MODE_SKIP: f64 = 0.0;
/// The mode of an ascending loop: the body runs while the counter is at most the limit.
pub const MODE_ASC: f64 = 1.0;
/// The mode of a descending loop: the body runs while the counter is at least the limit.
pub const MODE_DESC: f64 = -1.0;
/// The mode of a counted loop: the body runs while the remaining count is nonnegative.
pub const MODE_REM: f64 = 2.0;

/// The magnitude at or past which the window's operands leave the row. Below it every operand is an `i32` integer
/// or a binary64 of the same range, so the counter, limit and count are exact in binary64, and a value the loop
/// continues with is boxed as the integer Lua holds (`Value::number_inline`).
const I32_BOUND: f64 = 2_147_483_648.0;

/// The largest magnitude of a loop bound whose type facts prove it small: the counter, limit and count stay well
/// inside the `i32` range the staged row boxes exactly.
const PROVEN_LIMIT: i64 = 1_i64 << 29;
/// The largest magnitude of a step whose type facts prove it small. A proven step is also nonzero.
const PROVEN_STEP: i64 = 1_i64 << 28;
const _: () = assert!(PROVEN_LIMIT + PROVEN_STEP <= i32::MAX as i64);

/// The staged row and exact VM fallback use the same decoded edge.
#[derive(Clone, Copy, Debug)]
pub struct CountedLoop {
    pub(crate) window: LoopWindow,
    pub(crate) phase: LoopPhase,
    pub(crate) target: u32,
    #[cfg(not(stencil_build))]
    pub(crate) trips: Option<Trips>,
}

#[cfg(not(stencil_build))]
impl CountedLoop {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn decode(instruction: WideInstruction) -> Option<Self> {
        let (base, phase) = match instruction.op() {
            Op::CountedLoopPrep => (instruction.register_a(), LoopPhase::Prep),
            Op::CountedLoopStep => (
                instruction.register_b(),
                LoopPhase::Step { register: instruction.register_a() },
            ),
            _ => return None,
        };
        Some(Self {
            window: LoopWindow::new(base)?,
            phase,
            target: instruction.jump_target(),
            trips: None,
        })
    }
}

/// The frame supplies the branch target for either phase.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    edge: CountedLoop,
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    if let Some(trips) = edge.trips {
        return trips.control(stage, frame, edge.phase, edge.window);
    }
    // A tagged window already carries its prepared count. Only unboxed rows
    // reconstruct the edge from the limit and direction.
    if frame.tagged_number_fact().is_none()
        && let Some(result) = bounded::integer_window(stage, frame, edge.phase, edge.window)
    {
        return result;
    }
    match edge.phase {
        LoopPhase::Prep => prepare(stage, frame, edge.window),
        LoopPhase::Step { register } => advance(stage, frame, register, edge.window),
    }
}

/// The Number `register` holds, read at the frame's `miss` edge; `None` where it is no Number.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    miss: S::Miss,
    register: Register,
) -> Option<S::Word> {
    frame
        .number_operand(stage, Operand::register(register), miss)
        .map(super::Float64::word)
}

/// Whether the counter and step of the window are both integers, which Lua runs as a counted loop.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_loop<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> S::Cond {
    let counter = frame.tagged(stage, window.counter());
    let step = frame.tagged(stage, window.step());
    let counter_is_int = is_kind(stage, counter, Kind::Int32);
    let step_is_int = is_kind(stage, step, Kind::Int32);
    stage.both(counter_is_int, step_is_int)
}

/// Produce the window in the frame's representation. A tagged integer interpreted
/// as raw binary64 would become NaN. An unboxed frame needs no conversion.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn results<S: NumericStage + ArenaStage, F: NumericFrame<S>, const N: usize>(
    stage: &mut S,
    frame: &F,
    counted: S::Cond,
    words: [S::Word; N],
) -> ([S::Word; N], F::Fact) {
    let Some(fact) = frame.tagged_number_fact() else {
        return (words, frame.number_fact());
    };
    let mut tagged = words;
    for word in &mut tagged {
        let number = super::Float64::of_row(*word);
        let integer = stage.box_number(number);
        let float = stage.box_float(number);
        *word = stage.select(counted, integer, float);
    }
    (tagged, fact)
}

/// Leaves the row where the step is zero or the counter's or step's magnitude is not below `I32_BOUND` (a NaN
/// included): those are the VM's. The limit takes no guard; `limit::saturate` clamps it instead.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_operands<S: NumericStage>(
    stage: &mut S,
    miss: S::Miss,
    [counter, step]: [S::Word; 2],
) -> Option<()> {
    let zero = stage.f64_constant(0.0);
    let limit = stage.f64_constant(I32_BOUND);
    let step_is_zero = stage.float_eq(step, zero);
    stage.guard_false(step_is_zero, miss)?;
    for word in [counter, step] {
        let magnitude = stage.float_unary(FloatUnary::Abs, word);
        let within = stage.relation(NumberRelation::LessThan, Domain::Float64, magnitude, limit);
        let beyond = stage.not(within);
        stage.guard_false(beyond, miss)?;
    }
    Some(())
}

/// Whether the loop runs no iteration: the counter starts past the limit in the direction of the step. A NaN
/// operand never skips (the comparisons are false), which is Lua's rule.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn skips<S: NumericStage>(
    stage: &mut S,
    [counter, bound, _step]: [S::Word; 3],
    step_positive: S::Cond,
) -> S::Cond {
    let past = stage.relation(NumberRelation::GreaterThan, Domain::Float64, counter, bound);
    let before = stage.relation(NumberRelation::LessThan, Domain::Float64, counter, bound);
    let forward = stage.both(step_positive, past);
    let backward_step = stage.not(step_positive);
    let backward = stage.both(backward_step, before);
    stage.either(forward, backward)
}

/// The mode a prepared loop takes: a counted loop, or a NaN operand (one iteration), `MODE_REM`; else the
/// direction of the step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn mode_word<S: NumericStage>(
    stage: &mut S,
    counted: S::Cond,
    not_a_number: S::Cond,
    step_positive: S::Cond,
    skip: S::Cond,
) -> S::Word {
    let remaining = stage.f64_constant(MODE_REM);
    let ascending = stage.f64_constant(MODE_ASC);
    let descending = stage.f64_constant(MODE_DESC);
    let skipped = stage.f64_constant(MODE_SKIP);
    let direction = stage.select(step_positive, ascending, descending);
    let once = stage.either(counted, not_a_number);
    let running = stage.select(once, remaining, direction);
    stage.select(skip, skipped, running)
}

/// The count of a counted loop: the floor of the distance to the limit over the step's magnitude, which is the
/// number of iterations after the first. Zero for any other loop.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn remaining_count<S: NumericStage>(
    stage: &mut S,
    counted: S::Cond,
    [counter, bound, step]: [S::Word; 3],
    step_positive: S::Cond,
) -> S::Word {
    let zero = stage.f64_constant(0.0);
    let forward = stage.float_arithmetic(NumberArithmetic::Subtract, bound, counter);
    let backward = stage.float_arithmetic(NumberArithmetic::Subtract, counter, bound);
    let distance = stage.select(step_positive, forward, backward);
    let magnitude = stage.float_unary(FloatUnary::Abs, step);
    let quotient = stage.float_arithmetic(NumberArithmetic::Divide, distance, magnitude);
    let floor = stage.float_unary(FloatUnary::Floor, quotient);
    stage.select(counted, floor, zero)
}

/// The integer range the frame's type facts give `register`, where it keeps them.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int_range<S: Stage, F: Frame<S>>(frame: &F, register: Register) -> Option<IntRange> {
    frame.register_type(register)?.int_range()
}

/// Whether the frame's type facts prove the window's counter and limit within `PROVEN_LIMIT` and its step within
/// `PROVEN_STEP` and nonzero. Then the exact operand check cannot leave the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn proven_bounds<S: Stage, F: Frame<S>>(frame: &F, window: LoopWindow) -> bool {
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

/// `CountedLoopPrep`: the window's counter, mode and count from its counter, limit and step. The edge goes to the
/// skip target where the loop runs no iteration. Operands the frame proves small skip the operand check.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn prepare<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let (Some(counter), Some(bound), Some(step)) = (
        number(stage, frame, miss, window.counter()),
        number(stage, frame, miss, window.limit()),
        number(stage, frame, miss, window.step()),
    ) else {
        return Step::Unresolved;
    };
    if !proven_bounds::<S, F>(frame, window) && exact_operands(stage, miss, [counter, step]).is_none() {
        return Step::Unresolved;
    }
    let counted = integer_loop(stage, frame, window);
    let zero = stage.f64_constant(0.0);
    let step_positive = stage.relation(NumberRelation::GreaterThan, Domain::Float64, step, zero);
    let bound = limit::saturate(stage, counted, step_positive, bound);
    let operands = [counter, bound, step];
    let not_a_number = any_not_a_number(stage, operands);
    let skip = skips(stage, operands, step_positive);
    let mode = mode_word(stage, counted, not_a_number, step_positive, skip);
    let not_nan = stage.not(not_a_number);
    let counting = stage.both(counted, not_nan);
    let remaining = remaining_count(stage, counting, operands, step_positive);
    let ([counter, remaining, mode], fact) =
        results(stage, frame, counted, [counter, remaining, mode]);
    Row::write(window.counter(), counter, fact)
        .seq(Row::write(window.remaining(), remaining, fact))
        .seq(Row::write(window.mode(), mode, fact))
        .branch(stage, frame, skip)
}

/// Whether any operand is NaN: a binary64 word is not equal to itself exactly then.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn any_not_a_number<S: NumericStage>(
    stage: &mut S,
    [counter, bound, step]: [S::Word; 3],
) -> S::Cond {
    let counter_nan = stage.float_eq(counter, counter);
    let bound_nan = stage.float_eq(bound, bound);
    let step_nan = stage.float_eq(step, step);
    let not_counter = stage.not(counter_nan);
    let not_bound = stage.not(bound_nan);
    let not_step = stage.not(step_nan);
    let either_counter = stage.either(not_counter, not_bound);
    stage.either(either_counter, not_step)
}

/// `CountedLoopStep`: advances the window's counter by its step and its count by one, defines the visible
/// register with the new counter, and continues at the head where the loop runs on.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn advance<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    window: LoopWindow,
) -> Step<S::Word, F::Control> {
    let Some(([next_bits, left_bits], fact, cont)) = integer_step(stage, frame, window, Check::Known)
        .or_else(|| number_step(stage, frame, window))
    else {
        return Step::Unresolved;
    };
    advance_effects(window, register, [next_bits, left_bits], fact).branch(stage, frame, cont)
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

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn advance_effects<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    window: LoopWindow,
    register: Register,
    [next_bits, left_bits]: [S::Word; 2],
    fact: F::Fact,
) -> Row<S, F, impl Effects<S, F>> {
    Row::write(window.counter(), next_bits, fact)
        .seq(Row::write(window.remaining(), left_bits, fact))
        .seq(Row::write(register, next_bits, fact))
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
    let mut int = |r| frame.int_register(stage, r, miss).map(super::Int32::word);
    let counter = int(window.counter())?;
    let step = int(window.step())?;
    let remaining = int(window.remaining())?;
    let (next, overflow) = stage.int_arithmetic(NumberArithmetic::Add, counter, step);
    let negative = stage.i32_is_negative(remaining);
    let wide = stage.either(overflow, negative);
    let narrow = stage.not(wide);
    check.holds(stage, narrow, miss)?;
    let one = stage.i32_constant(1);
    let left = stage.int_wrapping(NumberArithmetic::Subtract, remaining, one);
    let done = stage.i32_is_zero(remaining);
    let words = [frame.int_result(stage, next), frame.int_result(stage, left)];
    Some((words, frame.int_fact(), stage.not(done)))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: LoopWindow,
) -> Option<([S::Word; 2], F::Fact, S::Cond)> {
    let miss = frame.miss();
    let mut read = |r| number(stage, frame, miss, r);
    let counter = read(window.counter())?;
    let bound = read(window.limit())?;
    let step = read(window.step())?;
    let remaining = read(window.remaining())?;
    let mode = read(window.mode())?;
    let one = stage.f64_constant(1.0);
    let next = stage.float_arithmetic(NumberArithmetic::Add, counter, step);
    let left = stage.float_arithmetic(NumberArithmetic::Subtract, remaining, one);
    let counted = stage.f64_constant(MODE_REM);
    let is_counted = stage.float_eq(mode, counted);
    let cont = continues(stage, [next, bound, left], mode, is_counted);
    let ([next_bits, left_bits], fact) = results(stage, frame, is_counted, [next, left]);
    Some(([next_bits, left_bits], fact, cont))
}

/// Whether the loop continues after the step: its count is nonnegative in a counted loop, the counter is within
/// the limit in the loop's direction otherwise.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn continues<S: NumericStage>(stage: &mut S, [next, bound, left]: [S::Word; 3], mode: S::Word, is_counted: S::Cond) -> S::Cond {
    let zero = stage.f64_constant(0.0);
    let ascending_constant = stage.f64_constant(MODE_ASC);
    let is_ascending = stage.float_eq(mode, ascending_constant);
    let counting = stage.relation(NumberRelation::GreaterEqual, Domain::Float64, left, zero);
    let up = stage.relation(NumberRelation::LessEqual, Domain::Float64, next, bound);
    let down = stage.relation(NumberRelation::GreaterEqual, Domain::Float64, next, bound);
    let not_ascending = stage.not(is_ascending);
    let ascent = stage.both(is_ascending, up);
    let descent = stage.both(not_ascending, down);
    let order = stage.either(ascent, descent);
    let counted_cont = stage.both(is_counted, counting);
    let not_counted = stage.not(is_counted);
    let ordered = stage.both(not_counted, order);
    stage.either(counted_cont, ordered)
}

#[cfg(not(stencil_build))]
mod repeat;
#[cfg(all(test, not(stencil_build)))]
#[path = "counted_loop/edge_tests.rs"]
mod edge_tests;

#[path = "counted_loop/bounded.rs"]
mod bounded;
#[path = "counted_loop/limit.rs"]
mod limit;

#[cfg(not(stencil_build))]
#[path = "counted_loop/trips.rs"]
mod trips;
#[cfg(not(stencil_build))]
pub use trips::Trips;

/// The window registers a `Prep` row reads (`inputs`).
const PREP_INPUTS: usize = 3;
/// The window registers a `Step` row reads (`inputs`).
const STEP_INPUTS: usize = 5;

#[cfg(not(stencil_build))]
pub(crate) fn inputs(instruction: WideInstruction) -> Option<impl Iterator<Item = Register>> {
    let edge = CountedLoop::decode(instruction)?;
    let count = if matches!(edge.phase, LoopPhase::Prep) { PREP_INPUTS } else { STEP_INPUTS };
    Some(edge.window.registers().into_iter().take(count))
}

#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
fn refine_counter<S: NumericStage, F: super::ArithFrame<S>>(
    frame: &mut F,
    phase: LoopPhase,
    window: LoopWindow,
) {
    if let (Some(start), Some(limit)) = (
        int_range::<S, F>(frame, window.counter()),
        int_range::<S, F>(frame, window.limit()),
    ) {
        let interval = crate::typed_ir::Type::int(start.join(limit));
        match phase {
            LoopPhase::Prep => frame.refine(window.counter(), interval, super::Edge::Following),
            LoopPhase::Step { register } => {
                frame.refine(window.counter(), interval, super::Edge::Target);
                frame.refine(register, interval, super::Edge::Target);
            }
        }
    }
}
