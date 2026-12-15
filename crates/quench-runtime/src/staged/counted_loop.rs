//! The counted numeric `for` loop as two staged rows (`Operation::CountedLoop`, `Op::CountedLoopPrep` and
//! `Op::CountedLoopStep`), the one definition of Lua 5.4's numeric `for` preparation and step over `Stage`.
//!
//! The window holds five Lua numbers from its base: the counter, the limit, the step, the remaining count and the
//! mode. A loop of two integers counts its iterations (`MODE_REM`: the count excludes the first iteration); a loop
//! of any other numbers compares its counter with the limit in the direction of the step (`MODE_ASC`, `MODE_DESC`).
//! Each window operand is read as a Number (`NumericFrame::number_operand`), so a string or any other value leaves
//! the row to the VM's exact path (`vm::counted_loop`), which raises Lua's errors. So does a zero step, a NaN, and a
//! magnitude at or past `I32_BOUND`: the VM's general path runs every loop Lua's integer arithmetic makes exact,
//! with an unsigned count of any size, and the row's boxed words are exact only inside the `i32` range.
//! A `Bounds::Small` prepare (the front end proved its bounds are small integers) skips that operand check.

use super::math::FloatUnary;
use super::value::is_int;
use super::{Domain, NumericFrame, NumericStage, Step};
#[cfg(not(stencil_build))]
use crate::bytecode::{InstructionField, Op, WideInstruction};
use crate::bytecode::{Operand, Register};
use crate::vm::operations::{NumberArithmetic, NumberRelation};

/// Which half of the loop a row is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoopPhase {
    /// `CountedLoopPrep`: prepares the window and skips the loop where it runs no iteration.
    Prep,
    /// `CountedLoopStep`: advances the counter at the end of the body and continues at the head.
    Step,
}

/// Proof carried into the single counted-loop row.
#[derive(Clone, Copy, Debug)]
pub enum Bounds {
    Checked,
    Small,
    #[cfg(not(stencil_build))]
    Trips(Trips),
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

/// The window of a counted loop: its base register, the counter at offset 0.
#[derive(Clone, Copy)]
pub(crate) struct Window(pub(crate) Register);

impl Window {
    pub(crate) const fn counter(self) -> Register {
        self.0
    }
    pub(crate) const fn limit(self) -> Register {
        self.counter() + 1
    }
    pub(crate) const fn step(self) -> Register {
        self.limit() + 1
    }
    pub(crate) const fn remaining(self) -> Register {
        self.step() + 1
    }
    pub(crate) const fn mode(self) -> Register {
        self.remaining() + 1
    }
}

#[cfg(not(stencil_build))]
const _: () = assert!(Window(0).mode() + 1 == crate::bytecode::LOOP_WINDOW_LEN);

/// Preparation initializes the scratch words. Only the back edge consumes them.
#[cfg(not(stencil_build))]
pub(crate) fn inputs(instruction: WideInstruction) -> Option<std::ops::RangeInclusive<Register>> {
    use super::Operation;
    let Operation::CountedLoop { phase, window, .. } =
        Operation::<(), ()>::decode_counted_loop(instruction)?
    else {
        return None;
    };
    let window = Window(window);
    let last = match phase {
        LoopPhase::Prep => window.step(),
        LoopPhase::Step => window.mode(),
    };
    Some(window.counter()..=last)
}

#[cfg(not(stencil_build))]
impl<W, P> super::Operation<W, P> {
    /// The counted-loop operation `instruction` denotes: `CountedLoopPrep` (window `a`, target `imm`) or
    /// `CountedLoopStep` (visible register `a`, window `b`, head `imm`).
    #[inline(always)]
    pub(crate) fn decode_counted_loop(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::CountedLoopPrep => Self::CountedLoop {
                phase: LoopPhase::Prep,
                register: instruction.a(),
                window: instruction.a(),
                target: instruction.imm(),
                bounds: if instruction
                    .boolean_field(InstructionField::C)
                    .unwrap_or(false)
                {
                    Bounds::Small
                } else {
                    Bounds::Checked
                },
            },
            Op::CountedLoopStep => Self::CountedLoop {
                phase: LoopPhase::Step,
                register: instruction.a(),
                window: instruction.b(),
                target: instruction.imm(),
                bounds: Bounds::Checked,
            },
            _ => return None,
        })
    }
}

/// The counted loop row `phase` runs over the window at `window`, defining the visible register `register` where
/// it steps. Its edge is the frame's (`branch`): the skip of `Prep`, the head of `Step`, both the instruction's target.
#[inline(always)]
pub(crate) fn step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    phase: LoopPhase,
    register: Register,
    window: Register,
    bounds: Bounds,
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    if let Bounds::Trips(count) = bounds {
        return count.control(stage, frame, phase, window);
    }
    let window = Window(window);
    let tagged = frame.tagged_number_fact();
    // Resumable windows initialize and maintain the full count, including
    // on steps where an integer comparison decides the continuation.
    if (phase == LoopPhase::Step || tagged.is_none())
        && let Some(result) = integer_window(stage, frame, phase, register, window)
    {
        return result;
    }
    let Some(fact) = tagged else {
        return Step::Unresolved;
    };
    let tagged = TaggedWindow { window, fact };
    match phase {
        LoopPhase::Prep => prepare(stage, frame, tagged, matches!(bounds, Bounds::Small)),
        LoopPhase::Step => advance(stage, frame, register, tagged),
    }
}

#[path = "counted_loop/bounded.rs"]
mod bounded;
use bounded::integer_window;

#[cfg(not(stencil_build))]
mod trips;
#[cfg(not(stencil_build))]
pub use trips::Trips;

/// A typed loop's taken counter lies between the start and the limit.
/// Seed this interval before inner cycles can widen the outer counter.
#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
fn refine_counter<S: NumericStage, F: super::ArithFrame<S>>(
    frame: &mut F,
    phase: LoopPhase,
    visible: Register,
    window: Window,
) {
    let range = |reg| frame.register_type(reg).and_then(|ty| ty.int_range());
    if let (Some(start), Some(limit)) = (range(window.counter()), range(window.limit())) {
        let interval = crate::typed_ir::Type::int(start.join(limit));
        match phase {
            LoopPhase::Prep => frame.refine(window.counter(), interval, super::Edge::Following),
            LoopPhase::Step => {
                frame.refine(window.counter(), interval, super::Edge::Target);
                frame.refine(visible, interval, super::Edge::Target);
            }
        }
    }
}

/// The Number `register` holds, read at the frame's `miss` edge; `None` where it is no Number.
#[inline(always)]
fn number<S: NumericStage, F: NumericFrame<S>>(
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
#[inline(always)]
fn integer_loop<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    window: Window,
) -> S::Cond {
    let counter = frame.tagged(stage, window.counter());
    let step = frame.tagged(stage, window.step());
    let counter_is_int = is_int(stage, counter);
    let step_is_int = is_int(stage, step);
    stage.both(counter_is_int, step_is_int)
}

/// Only an edge with a tagged frame can provision this window. Boxing
/// and the corresponding register write must use the same representation.
struct TaggedWindow<T> {
    window: Window,
    fact: T,
}

impl<T: Copy> TaggedWindow<T> {
    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    fn write<S: NumericStage, F: NumericFrame<S, Fact = T>>(
        &self,
        stage: &mut S,
        frame: &mut F,
        register: Register,
        counted: S::Cond,
        word: S::Word,
    ) {
        let number = super::Float64::of_row(word);
        let integer = stage.box_number(number);
        let float = stage.box_float(number);
        let bits = stage.select(counted, integer, float);
        frame.write(stage, register, bits, self.fact);
    }
}

/// Leaves the row where the step is zero or an operand's magnitude is not below `I32_BOUND` (a NaN included): those
/// are the VM's.
#[inline(always)]
fn exact_operands<S: NumericStage>(
    stage: &mut S,
    miss: S::Miss,
    operands: [S::Word; 3],
) -> Option<()> {
    let zero = stage.f64_constant(0.0);
    let limit = stage.f64_constant(I32_BOUND);
    let [counter, bound, step] = operands;
    let step_is_zero = stage.float_eq(step, zero);
    stage.guard_false(step_is_zero, miss)?;
    for word in [counter, bound, step] {
        let magnitude = stage.float_unary(FloatUnary::Abs, word);
        let within = stage.relation(NumberRelation::LessThan, Domain::Float64, magnitude, limit);
        let beyond = stage.not(within);
        stage.guard_false(beyond, miss)?;
    }
    Some(())
}

/// Whether the loop runs no iteration: the counter starts past the limit in the direction of the step. A NaN
/// operand never skips (the comparisons are false), which is Lua's rule.
#[inline(always)]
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
#[inline(always)]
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
#[inline(always)]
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

/// `CountedLoopPrep`: the window's counter, mode and count from its counter, limit and step. The edge goes to the
/// skip target where the loop runs no iteration. A `Bounds::Small` prepare skips the operand check.
#[inline(always)]
fn prepare<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    tagged: TaggedWindow<F::Fact>,
    static_range: bool,
) -> Step<S::Word, F::Control> {
    let window = tagged.window;
    let miss = frame.miss();
    let (Some(counter), Some(bound), Some(step)) = (
        number(stage, frame, miss, window.counter()),
        number(stage, frame, miss, window.limit()),
        number(stage, frame, miss, window.step()),
    ) else {
        return Step::Unresolved;
    };
    let operands = [counter, bound, step];
    if !static_range && exact_operands(stage, miss, operands).is_none() {
        return Step::Unresolved;
    }
    let counted = integer_loop(stage, frame, window);
    let zero = stage.f64_constant(0.0);
    let step_positive = stage.relation(NumberRelation::GreaterThan, Domain::Float64, step, zero);
    let not_a_number = any_not_a_number(stage, operands);
    let skip = skips(stage, operands, step_positive);
    let mode = mode_word(stage, counted, not_a_number, step_positive, skip);
    let not_nan = stage.not(not_a_number);
    let counting = stage.both(counted, not_nan);
    let remaining = remaining_count(stage, counting, operands, step_positive);
    tagged.write(stage, frame, window.counter(), counted, counter);
    tagged.write(stage, frame, window.remaining(), counted, remaining);
    tagged.write(stage, frame, window.mode(), counted, mode);
    Step::Control(frame.branch(stage, skip))
}

/// Whether any operand is NaN: a binary64 word is not equal to itself exactly then.
#[inline(always)]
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
#[inline(always)]
fn advance<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    tagged: TaggedWindow<F::Fact>,
) -> Step<S::Word, F::Control> {
    let window = tagged.window;
    let miss = frame.miss();
    let (Some(counter), Some(bound), Some(step), Some(remaining), Some(mode)) = (
        number(stage, frame, miss, window.counter()),
        number(stage, frame, miss, window.limit()),
        number(stage, frame, miss, window.step()),
        number(stage, frame, miss, window.remaining()),
        number(stage, frame, miss, window.mode()),
    ) else {
        return Step::Unresolved;
    };
    let one = stage.f64_constant(1.0);
    let next = stage.float_arithmetic(NumberArithmetic::Add, counter, step);
    let left = stage.float_arithmetic(NumberArithmetic::Subtract, remaining, one);
    let cont = continues(stage, [next, bound, left], mode);
    let counted = stage.f64_constant(MODE_REM);
    let is_counted = stage.float_eq(mode, counted);
    tagged.write(stage, frame, window.counter(), is_counted, next);
    tagged.write(stage, frame, window.remaining(), is_counted, left);
    tagged.write(stage, frame, register, is_counted, next);
    Step::Control(frame.branch(stage, cont))
}

/// Whether the loop continues after the step: its count is nonnegative in a counted loop, the counter is within
/// the limit in the loop's direction otherwise.
#[inline(always)]
fn continues<S: NumericStage>(
    stage: &mut S,
    [next, bound, left]: [S::Word; 3],
    mode: S::Word,
) -> S::Cond {
    let zero = stage.f64_constant(0.0);
    let ascending_constant = stage.f64_constant(MODE_ASC);
    let counted_constant = stage.f64_constant(MODE_REM);
    let is_counted = stage.float_eq(mode, counted_constant);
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
