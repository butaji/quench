//! The bitwise rows: the int32 operators `&`, `|`, `^` and the shifts, and `~`, with the zero-fill shift's binary64
//! widening where a tagged frame keeps it.

use super::super::{Float64, Int32};
use super::*;

/// Residual form of a proved int32 AND. Share the bitwise word and result rules.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn masked<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S, frame: &mut F, destination: Register, source: Register, ceiling: Option<Ceiling>, mask: i32,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let Some(value) = int32_word(stage, frame, Operand::register(source), miss) else {
        return Step::Unresolved;
    };
    let value = if let Some(bound) = ceiling {
        let limit = match bound {
            Ceiling::Constant(n) => Int32::constant(stage, n),
            Ceiling::Register(reg) => {
                let Some(limit) = int32_word(stage, frame, Operand::register(reg), miss) else {
                    return Step::Unresolved;
                };
                limit
            }
        };
        super::super::math::int_extreme(stage, false, value.word(), limit.word())
    } else {
        value.word()
    };
    let bits = Int32::constant(stage, mask);
    let mut result = stage.int_bitwise(NumberBitwise::And, value, bits.word());
    // Keep an empty loop empty when its guard reads a record.
    if mask != !0 && matches!(ceiling, Some(Ceiling::Constant(_))) {
        let one = Int32::constant(stage, 1);
        result = super::super::math::int_extreme(stage, true, result, one.word());
    }
    define_int(stage, frame, destination, result)
}

/// The mask of an int32 shift count's bits: 31.
const SHIFT_COUNT_MASK: u64 = 31;

/// The bitwise `operation` of two operands' ToInt32, defining its int32 in `destination`. A
/// zero-fill shift leaves where its count is zero and its dividend negative (the Number is above
/// `i32::MAX`, which no int32 holds).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn bitwise_value<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: BitwiseOperation,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let read = match op.mode {
        ArithmeticMode::Canonical => bitwise_word::<S, F>,
        ArithmeticMode::Exact => int32_word::<S, F>,
    };
    let Some(left) = read(stage, frame, op.left, miss).map(Int32::word) else {
        return Step::Unresolved;
    };
    let Some(right) = read(stage, frame, op.right, miss).map(Int32::word) else {
        return Step::Unresolved;
    };
    let bits = if op.mode == ArithmeticMode::Exact {
        let Some(bits) = exact_bits(stage, op.operation, left, right, miss) else {
            return Step::Unresolved;
        };
        bits
    } else {
        if op.operation == NumberBitwise::ShiftRightUnsigned
            && let Some(step) = unsigned_shift(stage, frame, op.destination, (left, right), miss)
        {
            return step;
        }
        stage.int_bitwise(op.operation, left, right)
    };
    define_int(stage, frame, op.destination, bits)
}

#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
fn exact_bits<S: NumericStage>(
    stage: &mut S,
    operation: NumberBitwise,
    left: S::Word,
    right: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    match operation {
        NumberBitwise::ShiftLeft => shift::Shift::<true>.checked(stage, left, right, miss),
        NumberBitwise::ShiftRightUnsigned => shift::Shift::<false>.checked(stage, left, right, miss),
        _ => Some(stage.int_bitwise(operation, left, right)),
    }
}

/// The zero-fill shift `>>>` of `left` by `right`: a count of zero over a negative dividend is above int32, which a
/// frame of tagged words writes as its boxed binary64 and any other frame leaves at. `None` where the int32 result
/// is the common one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unsigned_shift<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<Step<S::Word, F::Control>> {
    let count = stage.and_imm(right, SHIFT_COUNT_MASK);
    let zero_count = stage.eq_imm(count, 0u64);
    let negative = stage.i32_is_negative(left);
    let widens = stage.both(zero_count, negative);
    if let Some(fact) = frame.tagged_number_fact() {
        return Some(tagged_unsigned_shift(
            stage,
            frame,
            destination,
            (left, right, widens),
            (NumberBitwise::ShiftRightUnsigned, fact),
        ));
    }
    stage
        .guard_false(widens, miss)
        .is_none()
        .then_some(Step::Unresolved)
}

/// The tagged zero-fill shift: the result past int32 (`x >>> 0` of a negative `x`) is its boxed binary64 word,
/// under the one tagged fact, else the int32 bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn tagged_unsigned_shift<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right, widens): (S::Word, S::Word, S::Cond),
    (operation, fact): (NumberBitwise, F::Fact),
) -> Step<S::Word, F::Control> {
    let bits = stage.int_bitwise(operation, left, right);
    let int = frame.int_result(stage, bits);
    let result = stage.choose(
        widens,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let number = stage.u32_to_f64(left);
            stage.box_number(Float64::of_row(number))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |_| int,
    );
    frame.write(stage, destination, result, fact);
    Step::Value(result)
}

/// `~source` of an int32 `source`: `-1 - source`, which never overflows.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn bitwise_not<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: BitwiseNotOperation,
) -> Step<S::Word, F::Control> {
    let BitwiseNotOperation {
        destination,
        source,
    } = op;
    let miss = frame.miss();
    let Some(value) = frame.int_operand(stage, source, miss).map(Int32::word) else {
        return general_unary(
            stage,
            frame,
            crate::vm::operations::unary_operator::BitwiseNot,
            (destination, source),
        );
    };
    let all_ones = stage.i32_constant(-1);
    // `~x` is `-1 - x`, an int32 for every int32 `x` (its extremes map onto each other) and never `-0`: no test.
    int_arithmetic_result(
        stage,
        frame,
        destination,
        all_ones,
        value,
        NumberArithmetic::Subtract,
        (Overflow::Impossible, NegativeZero::Ignore),
        miss,
    )
}
