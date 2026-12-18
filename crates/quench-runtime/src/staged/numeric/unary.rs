//! The unary and update rows: `+x`, `-x`, `++`/`--` and ToNumeric of a Number, each leaving to the VM's operator
//! where its words do not decide it.

use super::super::{AllocKind, CallKind, Float64, Int32, NumericUpdate, callout};
use super::arithmetic::{EXACT_OVERFLOW, NOT_INT32, float_input, packed_exact_int};
use super::operands::float_word;
use super::*;

/// The int32 operation that leaves at an overflow and at a negative zero.
const LEAVES: (Overflow, NegativeZero) = (Overflow::Exit, NegativeZero::Exit);

/// `operation` of one Number `source` in `domain`; a negation of `i32::MIN` widens and
/// leaves at the miss edge, since its Number result is no int32.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn unary<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: UnaryOperation,
) -> Step<S::Word, F::Control> {
    if op.mode == ArithmeticMode::Exact && op.operation == NumberUnary::Negate {
        return exact_unary(stage, frame, op);
    }
    let UnaryOperation {
        destination,
        source,
        operation,
        domain,
        mode: _,
    } = op;
    let miss = frame.miss();
    match domain {
        Domain::Float64 => {
            let Some(value) = float_word(stage, frame, source, miss).map(Float64::word) else {
                return Step::Unresolved;
            };
            float_unary(stage, frame, destination, value, operation, ArithmeticMode::Canonical)
        }
        Domain::Int32 => {
            // A Number operand past the int32 domain (a double, `-0`, `i32::MIN`'s negation) takes the
            // float row before the VM's operator: only a non-Number leaves.
            let Some(value) = frame.int_operand(stage, source, miss).map(Int32::word) else {
                return float_or_general_unary(stage, frame, destination, source, operation);
            };
            int32_unary(stage, frame, destination, source, operation, value, miss)
        }
    }
}

/// Exact (Lua) negation in `Domain::Int32` (interpreter/fast-lane) or `Domain::Float64` (`b-jit`):
/// `-0` stays `Int32(0)`, overflowing `i32::MIN` falls back to `general_unary` (`Int64`), and floats preserve `Float64` via `box_float`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_unary<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: UnaryOperation,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    if op.domain == Domain::Int32 {
        let Some(value) = frame.int_operand(stage, op.source, miss).map(Int32::word) else {
            return if frame.tagged_number_fact().is_some() {
                exact_float_domain_negate(stage, frame, op, miss)
            } else {
                Step::Unresolved
            };
        };
        let zero = stage.i32_constant(0);
        return match int_arithmetic_result(
            stage,
            frame,
            op.destination,
            zero,
            value,
            NumberArithmetic::Subtract,
            (Overflow::Exit, NegativeZero::Ignore),
            miss,
        ) {
            Step::Unresolved if frame.tagged_number_fact().is_some() => general_unary(
                stage,
                frame,
                unary_operator(op.operation, op.mode),
                (op.destination, op.source),
            ),
            step => step,
        };
    }
    exact_float_domain_negate(stage, frame, op, miss)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_float_domain_negate<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: UnaryOperation,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    let Some(fact) = frame.tagged_number_fact() else {
        if !float_input::<S, F>(frame, op.source) {
            return Step::Unresolved;
        }
        return match float_word(stage, frame, op.source, miss).map(Float64::word) {
            Some(value) => float_unary(stage, frame, op.destination, value, op.operation, ArithmeticMode::Exact),
            None => Step::Unresolved,
        };
    };
    let word = match fast_int(stage, frame, op.source) {
        Some((int_word, test)) => exact_tagged_int_negate(stage, frame, op.source, (int_word, test), miss),
        None => exact_float_negate_word(stage, frame, op.source, miss),
    };
    match word {
        Some(word) => {
            frame.write(stage, op.destination, word, fact);
            Step::Value(word)
        }
        None => general_unary(
            stage,
            frame,
            unary_operator(op.operation, op.mode),
            (op.destination, op.source),
        ),
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_tagged_int_negate<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Operand,
    (int_word, test): (S::Word, Option<S::Cond>),
    miss: S::Miss,
) -> Option<S::Word> {
    let zero = stage.i32_constant(0);
    let packed = packed_exact_int(stage, NumberArithmetic::Subtract, (zero, int_word), [None, test]);
    let fits = stage.ne_imm(packed, EXACT_OVERFLOW);
    stage.guard(fits, miss)?;
    let boxes = frame.boxes_ints();
    let was_int = stage.ne_imm(packed, NOT_INT32);
    stage.choose_leaving(
        was_int,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| Some(super::frame::box_int_word(stage, boxes, packed)),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| exact_float_negate_word(stage, frame, source, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_float_negate_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let value = float_word(stage, frame, source, miss)?.word();
    let result = stage.float_negate(value);
    Some(stage.box_float(Float64::of_row(result)))
}

/// `operation` of the binary64 `value`, defining `destination` with the result.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn float_unary<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    value: S::Word,
    operation: NumberUnary,
    mode: ArithmeticMode,
) -> Step<S::Word, F::Control> {
    let result = match operation {
        NumberUnary::Plus => value,
        NumberUnary::Negate => stage.float_negate(value),
    };
    if mode == ArithmeticMode::Exact {
        if let Some(fact) = frame.tagged_number_fact() {
            let word = stage.box_float(Float64::of_row(result));
            frame.write(stage, destination, word, fact);
            return Step::Value(word);
        }
        let word = frame.float_result(result);
        frame.write(stage, destination, word, frame.number_fact());
        return Step::Value(word);
    }
    define_number(stage, frame, destination, result)
}

/// `operation` of the int32 `value` of `source`: `+` keeps it, and `-` of a zero or of `i32::MIN` (whose
/// negation is no int32) takes the float or general row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int32_unary<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Operand,
    operation: NumberUnary,
    value: S::Word,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    match operation {
        NumberUnary::Plus => define_int(stage, frame, destination, value),
        NumberUnary::Negate => {
            // `-0` is no int32: a zero operand leaves, as `i32::MIN`'s overflow does; the VM's negation takes both.
            let zero_operand = stage.i32_is_zero(value);
            if stage.guard_false(zero_operand, miss).is_none() {
                return float_or_general_unary(stage, frame, destination, source, operation);
            }
            let zero = stage.i32_constant(0);
            match int_arithmetic_result(
                stage,
                frame,
                destination,
                zero,
                value,
                NumberArithmetic::Subtract,
                LEAVES,
                miss,
            ) {
                Step::Unresolved => {
                    float_or_general_unary(stage, frame, destination, source, operation)
                }
                step => step,
            }
        }
    }
}

/// `unary` of a Number operand in the float domain, else the VM's operator (`general_unary`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn float_or_general_unary<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Operand,
    operation: NumberUnary,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    match frame.number_operand(stage, source, miss).map(Float64::word) {
        Some(value) => float_unary(
            stage,
            frame,
            destination,
            value,
            operation,
            ArithmeticMode::Canonical,
        ),
        None => general_unary(
            stage,
            frame,
            unary_operator(operation, ArithmeticMode::Canonical),
            (destination, source),
        ),
    }
}

/// The oxc unary operator `operation` names, which the VM's `unary` takes (`Frame::general_unary`).
#[cfg(not(stencil_build))]
fn unary_operator(operation: NumberUnary, mode: ArithmeticMode) -> u32 {
    match (operation, mode) {
        (NumberUnary::Plus, _) => crate::vm::operations::unary_operator::UnaryPlus,
        (NumberUnary::Negate, ArithmeticMode::Canonical) => {
            crate::vm::operations::unary_operator::UnaryNegation
        }
        (NumberUnary::Negate, ArithmeticMode::Exact) => crate::bytecode::UNARY_OP_EXACT_NEG,
    }
}

/// The stencil build has no parser, and no stencil frame takes the VM's general operators
/// (`NumericFrame::general_operators`), so no operator code reaches a callout there.
#[cfg(stencil_build)]
fn unary_operator(_operation: NumberUnary, _mode: ArithmeticMode) -> u32 {
    u32::MAX
}

/// The VM's unary `operator` of the register `source`, defining `destination`, where the frame takes
/// the general operator in place (`NumericFrame::general_operators`); otherwise the row stays unresolved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn general_unary<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operator: u32,
    (destination, source): (Register, Operand),
) -> Step<S::Word, F::Control> {
    match source.register_index() {
        Some(value) if frame.general_operators() => {
            // A BigInt operand's operator allocates its result; ToPrimitive may run guest code and read the operand.
            stage.call(CallKind::Guest);
            stage.heap_read();
            stage.allocate(AllocKind::Storage);
            let answer = frame.general_unary(stage, operator, value);
            callout::defining(stage, frame, answer, Some(destination))
        }
        _ => Step::Unresolved,
    }
}

/// ToNumeric of a Number `source`: the Number itself, copied with its facts. Any other
/// value leaves (the interpreter converts a BigInt or a primitive by its general path).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn to_numeric<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: ToNumericOperation,
) -> Step<S::Word, F::Control> {
    let ToNumericOperation {
        destination,
        source,
    } = op;
    let miss = frame.miss();
    match frame.prove_number(stage, source, miss) {
        // ToNumeric of a Number is the Number itself: the source's own word in the representation its fact
        // names, never the proof's binary64 bits, which would turn an int32 into a double its int32 readers misread.
        Some(_) => {
            let word = frame.read(stage, source);
            let fact = frame.fact(source);
            frame.write(stage, destination, word, fact);
            Step::Value(word)
        }
        None => general_update(
            stage,
            frame,
            (NumericUpdate::ToNumeric, source),
            destination,
        ),
    }
}

/// `source ± 1` (`++`/`--`) of an int32 `source`: the int32 sum or difference with one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn increment<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: IncDecOperation,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let operation = if op.decrement {
        NumberArithmetic::Subtract
    } else {
        NumberArithmetic::Add
    };
    let update = (
        NumericUpdate::Step {
            decrement: op.decrement,
        },
        op.source,
    );
    let Some(value) = frame
        .int_register(stage, op.source, miss)
        .map(Int32::word)
    else {
        return float_increment(
            stage,
            frame,
            op.destination,
            (op.source, operation),
            update,
            miss,
        );
    };
    int32_increment(stage, frame, op, (value, operation), update, miss)
}

/// The int32 `value ± 1` of `op`'s destination; an overflow is the VM's update, which steps it as a double.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int32_increment<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: IncDecOperation,
    (value, operation): (S::Word, NumberArithmetic),
    update: (NumericUpdate, Register),
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    let one = stage.i32_constant(1);
    match int_arithmetic_result(
        stage,
        frame,
        op.destination,
        value,
        one,
        operation,
        (op.overflow, NegativeZero::Exit),
        miss,
    ) {
        Step::Unresolved => general_update(stage, frame, update, op.destination),
        step => step,
    }
}

/// `source ± 1` of a binary64 `source`, where the int32 operand was no int32: a stage that found it no int32 (the
/// interpreter's, or a tier that knows it a binary64) steps the binary64 by one; any other operand is the VM's update.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn float_increment<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (source, operation): (Register, NumberArithmetic),
    update: (NumericUpdate, Register),
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    let Some(number) = frame
        .number_operand(stage, Operand::register(source), miss)
        .map(Float64::word)
    else {
        return general_update(stage, frame, update, destination);
    };
    let one = stage.f64_constant(1.0);
    let result = stage.float_arithmetic(operation, number, one);
    define_number(stage, frame, destination, result)
}

/// The VM's numeric update `update` of its source register (`Frame::general_update`) defining `destination`,
/// where the frame takes the general operator in place (`NumericFrame::general_operators`); otherwise the
/// row stays unresolved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn general_update<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (update, source): (NumericUpdate, Register),
    destination: Register,
) -> Step<S::Word, F::Control> {
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    // ToNumeric may run valueOf (Guest), reads the operand, and a BigInt step allocates its result.
    stage.call(CallKind::Guest);
    stage.heap_read();
    stage.allocate(AllocKind::Storage);
    let answer = frame.general_update(stage, update, source);
    callout::defining(stage, frame, answer, Some(destination))
}
