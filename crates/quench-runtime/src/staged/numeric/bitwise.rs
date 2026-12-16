//! The bitwise rows: the int32 operators `&`, `|`, `^` and the shifts, and `~`, with the zero-fill shift's binary64
//! widening where a tagged frame keeps it. An `Exact` row (Lua 5.4's integer operators) reads a Number that is no
//! int32 by the integer rule: it must be integral and in i64 range, else it raises through the frame.

use super::super::math::FloatUnary;
use super::super::host_rows::{I64_BOUND_F64, I64_MIN_F64};
use super::super::{Float64, Int32};
use super::*;
use crate::staged::steps::Row;
use crate::staged::wasm::Width;
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator;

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
    if op.mode == ArithmeticMode::Exact {
        return exact_value(stage, frame, op);
    }
    let miss = frame.miss();
    let Some(left) = bitwise_word::<S, F>(stage, frame, op.left, miss).map(Int32::word) else {
        return Step::Unresolved;
    };
    let Some(right) = bitwise_word::<S, F>(stage, frame, op.right, miss).map(Int32::word) else {
        return Step::Unresolved;
    };
    if op.operation == NumberBitwise::ShiftRightUnsigned
        && let Some(step) = unsigned_shift(stage, frame, op.destination, (left, right), miss)
    {
        return step;
    }
    let bits = stage.int_bitwise(op.operation, left, right);
    define_int(stage, frame, op.destination, bits)
}

/// An `Exact` bitwise row. Two int32 operands run the int32 operation as they are. Otherwise both operands are
/// read as exact i64 words (`exact_operand`), the i64 operation runs on them, and its result defines the int32
/// it fits (`narrow_checked`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_value<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: BitwiseOperation,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let left32 = int32_word::<S, F>(stage, frame, op.left, miss);
    let right32 = int32_word::<S, F>(stage, frame, op.right, miss);
    if let (Some(left), Some(right)) = (left32, right32) {
        let Some(bits) = exact_bits(stage, op.operation, left.word(), right.word(), miss) else {
            return Step::Unresolved;
        };
        return define_int(stage, frame, op.destination, bits);
    }
    let Some(left) = exact_operand(stage, frame, op.left, miss) else {
        return Step::Unresolved;
    };
    let Some(right) = exact_operand(stage, frame, op.right, miss) else {
        return Step::Unresolved;
    };
    let Some(wide) = wide_bits(stage, op.operation, left, right) else {
        return Step::Unresolved;
    };
    let Some(bits) = narrow_checked(stage, wide, miss) else {
        return Step::Unresolved;
    };
    define_int(stage, frame, op.destination, bits)
}

/// `operand` as an exact i64 word: a Number by the integer rule (`integer_of_number`), where a Number with no
/// i64 representation raises through the frame's `integer_conversion_failed`. `None` where the frame leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_operand<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let number = frame.number_operand(stage, operand, miss)?.word();
    let integral = integral_in_i64(stage, number);
    stage.choose_leaving(
        integral,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| Some(stage.convert(ScalarConversionOperator::SaturateF64SignedI64, number)),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            frame.integer_conversion_failed(stage, number);
            None
        },
    )
}

/// Whether the binary64 `number` is an integer in i64 range: `trunc(number) == number` (NaN fails it) and
/// `-2^63 <= number < 2^63` (an infinity fails it). The truncation saturates, so it is total.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integral_in_i64<S: NumericStage>(stage: &mut S, number: S::Word) -> S::Cond {
    let truncated = stage.float_primitive(FloatUnary::Trunc, number);
    let integral = stage.relation(NumberRelation::Equal, Domain::Float64, truncated, number);
    let low = Float64::constant(stage, I64_MIN_F64).word();
    let high = Float64::constant(stage, I64_BOUND_F64).word();
    let above = stage.relation(NumberRelation::GreaterEqual, Domain::Float64, number, low);
    let below = stage.relation(NumberRelation::LessThan, Domain::Float64, number, high);
    let in_range = stage.both(above, below);
    stage.both(integral, in_range)
}

/// The i64 result of an `Exact` operator on two i64 words, as the interpreter's `extended_bitwise_i64` makes it.
/// `None` for the arithmetic right shift, which no `Exact` row takes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn wide_bits<S: NumericStage>(
    stage: &mut S,
    operation: NumberBitwise,
    left: S::Word,
    right: S::Word,
) -> Option<S::Word> {
    let width = Width::I64;
    Some(match operation {
        NumberBitwise::And => stage.operate(I64BinaryOperator::And, width, left, right),
        NumberBitwise::Or => stage.operate(I64BinaryOperator::Or, width, left, right),
        NumberBitwise::Xor => stage.operate(I64BinaryOperator::Xor, width, left, right),
        NumberBitwise::ShiftLeft => shift::Shift::<true>.run(stage, (left, right), &mut ()),
        NumberBitwise::ShiftRightUnsigned => shift::Shift::<false>.run(stage, (left, right), &mut ()),
        NumberBitwise::ShiftRight => return None,
    })
}

/// The int32 word of the i64 `wide` where it fits int32: its low word, sign-extended back, is `wide`. Else the row
/// leaves at `miss`, as an int32 result it cannot define.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn narrow_checked<S: NumericStage>(stage: &mut S, wide: S::Word, miss: S::Miss) -> Option<S::Word> {
    let low = stage.narrow(wide);
    let restored = stage.convert(ScalarConversionOperator::ExtendI32Signed, low);
    let fits = stage.eq(wide, restored);
    stage.guard(fits, miss)?;
    Some(low)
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
        NumberBitwise::And
        | NumberBitwise::Or
        | NumberBitwise::Xor
        | NumberBitwise::ShiftRight => Some(stage.int_bitwise(operation, left, right)),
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
