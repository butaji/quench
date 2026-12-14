//! The operand words a Number row reads: each operand's int32, binary64 or ToInt32 word, the int32 test a
//! register's tag makes, and the two definitions every row writes its result with.

use super::super::{Float64, Int32, IntOf, NumberOf, value};
use super::*;

/// Both operands in `domain`'s representation, each proved by the frame; `None` where either
/// is not.
#[inline(always)]
pub(super) fn operands<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    left: Operand,
    right: Operand,
    domain: Domain,
) -> Option<(S::Word, S::Word)> {
    let miss = frame.miss();
    Some(match domain {
        Domain::Int32 => (
            int32_word(stage, frame, left, miss)?.word(),
            int32_word(stage, frame, right, miss)?.word(),
        ),
        Domain::Float64 => (
            float_word(stage, frame, left, miss)?.word(),
            float_word(stage, frame, right, miss)?.word(),
        ),
    })
}

/// `operand`'s int32 word: a constant int32 is the stage's own constant (`i32_constant`), so a constant
/// left operand folds in every tier; any other operand is `int_operand`'s.
#[inline(always)]
fn int32_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
    miss: S::Miss,
) -> Option<IntOf<S>> {
    match frame.constant_operand(operand) {
        // A binary64 constant can also have a proven int32 home. This
        // conversion rejects negative zero and every inexact narrowing.
        Some(value) => Some(Int32::constant(stage, value.number_int32()?)),
        None => frame.int_operand(stage, operand, miss),
    }
}

/// `operand`'s ToInt32 word for a bitwise operator: a constant's ToInt32 is the stage's own constant
/// (`i32_constant`), else `int32_operand`'s.
#[inline(always)]
pub(in crate::staged) fn bitwise_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
    miss: S::Miss,
) -> Option<IntOf<S>> {
    match frame.constant_operand(operand) {
        Some(value) => {
            let int = match value.as_int() {
                Some(int) => int,
                None => crate::value::number_to_u32(value.as_number()?) as i32,
            };
            Some(Int32::constant(stage, int))
        }
        None => frame.int32_operand(stage, operand, miss),
    }
}

/// `operand`'s int32 as an exact integer operator reads it (`ArithmeticMode::Exact`): an int32
/// constant or an int32 word as it is; `None` for any other value, whose exact integer the VM
/// holds.
#[inline(always)]
pub(in crate::staged) fn exact_bitwise_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
    miss: S::Miss,
) -> Option<IntOf<S>> {
    match frame.constant_operand(operand) {
        Some(value) => Some(Int32::constant(stage, value.as_int()?)),
        None => frame.int_operand(stage, operand, miss),
    }
}

/// `operand`'s binary64 word: a constant Number is the stage's own constant (`f64_constant`), else
/// `number_operand`'s. Subsumes the constant-left Number handlers (`lane_operator_constant_left`, one per
/// operator): the operator is the row's, and the constant folds in every tier.
#[inline(always)]
fn float_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
    miss: S::Miss,
) -> Option<NumberOf<S>> {
    match frame.constant_operand(operand) {
        Some(value) => Some(Float64::constant(stage, value.as_number()?)),
        None => frame.number_operand(stage, operand, miss),
    }
}

/// `operand`'s int32 word for the int32 fast paths, with the test that makes it an int32 at run
/// time. A program constant that is an int32 is its own word with no test: its decode proved it,
/// so its tag is never read at run time. A register is its low word, tested by its tag unless the
/// frame's type fact already proves it an int32 (then the test is folded away: `None`). A frame that
/// keeps its Numbers unboxed (`tagged_number_fact` is `None`) has no tag to test, and boxing a binary64
/// register to test it would cost more than the binary64 path, so such a register takes that path.
/// `None` where the operand is neither, or a constant that is no int32, which keeps the binary64 path.
#[inline(always)]
pub(super) fn fast_int<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
) -> Option<(S::Word, Option<S::Cond>)> {
    match frame.constant_operand(operand) {
        Some(value) => Some((stage.i32_constant(value.as_int()?), None)),
        None => {
            let proven = operand
                .register_index()
                .and_then(|register| frame.register_type(register))
                .is_some_and(|ty| ty.is_int32());
            if !proven && frame.tagged_number_fact().is_none() {
                return frame.optional_int(stage, operand);
            }
            let bits = frame.operand_word(stage, operand)?;
            let test = (!proven).then(|| value::is_int(stage, bits));
            Some((stage.narrow(bits), test))
        }
    }
}

/// The conjunction of the int32 tests `fast_int` returned for the register operands, or `None` where
/// both operands are constants that need none.
#[inline(always)]
pub(super) fn both_tests<S: NumericStage>(
    stage: &mut S,
    tests: [Option<S::Cond>; 2],
) -> Option<S::Cond> {
    match tests {
        [Some(a), Some(b)] => Some(stage.both(a, b)),
        [Some(a), None] | [None, Some(a)] => Some(a),
        [None, None] => None,
    }
}

/// Defines `destination` with the int32 `word`, as the frame holds an int (`int_result`, of `int_fact`), and
/// returns it as the step's value.
#[inline(always)]
pub(super) fn define_int<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    word: S::Word,
) -> Step<S::Word, F::Control> {
    let result = frame.int_result(stage, word);
    let fact = frame.int_fact();
    frame.write(stage, destination, result, fact);
    Step::Value(result)
}

/// Defines `destination` with the binary64 `word` (of `number_fact`), and returns it as the step's value.
#[inline(always)]
pub(super) fn define_number<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    word: S::Word,
) -> Step<S::Word, F::Control> {
    let fact = frame.number_fact();
    frame.write(stage, destination, word, fact);
    Step::Value(word)
}
