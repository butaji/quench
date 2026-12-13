//! The kind a Number row defines, read off the row: the row run on the abstract stage over the
//! slots its operands' kinds prove (`kind_slots`), so a kind is what the one semantics computes and
//! no rule restates it. A row whose operands leave a guard undecided may leave at its miss, which a
//! closed image has no edge for: it defines no kind.

use super::super::kind_slots::{kind_of, number_kind, number_reals, operand_slot};
use super::super::kinds::Val;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::NumberOperation;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::{Abstract, AbstractValue, int_range, int_value};
use quench_runtime::staged::call_native::{MathCall, math_of_operands, math_operands};
use quench_runtime::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, Domain,
    NegativeZero, Overflow, RemainderOperation, UnaryOperation, kind, step_of,
};
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberUnary};

/// Where the row reads its operands and writes its result.
const LEFT: Register = 0;
const RIGHT: Register = 1;
const RESULT: Register = 2;
const REGISTERS: usize = 3;

/// The kind the row of `operation` (reading `LEFT` and `RIGHT`, defining `RESULT`) defines over the
/// slots `operands`, where they decide every guard it runs.
fn row_kind(operation: NumberOperation, operands: [Slot; 2]) -> Option<Val> {
    let mut frame = AbstractFrame::new(REGISTERS, Slot::ANY);
    frame.slots[usize::from(LEFT)] = operands[0];
    frame.slots[usize::from(RIGHT)] = operands[1];
    let mut stage = Abstract::default();
    step_of::<{ kind::ANY }, _, _>(&mut stage, &mut frame, operation);
    match stage.missed() {
        true => None,
        false => kind_of(frame.slots[usize::from(RESULT)]),
    }
}

/// The kind bitwise `operation` defines on operands of `kinds`, or the Numbers `constants` the build holds.
pub(in crate::aot::residual) fn bitwise(
    operation: NumberBitwise,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let row = NumberOperation::Bitwise(BitwiseOperation {
        destination: RESULT,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        operation,
        mode: ArithmeticMode::Canonical,
    });
    row_kind(row, operands(kinds, constants))
}

/// The slots of two operands of `kinds`, or of the Numbers `constants` the build holds.
fn operands(kinds: (&Val, &Val), constants: [Option<f64>; 2]) -> [Slot; 2] {
    [
        operand_slot(kinds.0, constants[0]),
        operand_slot(kinds.1, constants[1]),
    ]
}

/// The kind arithmetic `operation` defines in `domain` (its `-0` taken as `zero` says), where its row's
/// operands rule out every exit: an int32 row no overflow reaches, or the binary64 row.
pub(in crate::aot::residual) fn arithmetic(
    operation: NumberArithmetic,
    domain: Domain,
    zero: NegativeZero,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let row = NumberOperation::Arithmetic(ArithmeticOperation {
        destination: RESULT,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        operation,
        domain,
        overflow: Overflow::Exit,
        zero,
        mode: ArithmeticMode::Canonical,
    });
    in_domain(domain, row_kind(row, operands(kinds, constants))?)
}

/// The kind `-x` defines on an operand of kind `kind`: the int32 row's, where its operand decides
/// that the negation is an int32 (no zero, no `i32::MIN`), else the binary64 row's.
pub(in crate::aot::residual) fn negation(kind: &Val) -> Option<Val> {
    let row = |domain| {
        NumberOperation::Unary(UnaryOperation {
            destination: RESULT,
            source: Operand::register(LEFT),
            operation: NumberUnary::Negate,
            domain,
        })
    };
    let operands = [operand_slot(kind, None), Slot::ANY];
    row_kind(row(Domain::Int32), operands).or_else(|| row_kind(row(Domain::Float64), operands))
}

/// The kind `left % right` defines in `domain` over operands of `kinds` (or `constants`): an int32 row
/// whose operands rule out a zero divisor and a `-0`, or the binary64 row.
pub(in crate::aot::residual) fn remainder(
    domain: Domain,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let row = NumberOperation::Remainder(RemainderOperation {
        destination: RESULT,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        domain,
        zero: NegativeZero::Exit,
        divisor_nonzero: false,
        mode: ArithmeticMode::Canonical,
    });
    in_domain(domain, row_kind(row, operands(kinds, constants))?)
}

/// The kind `~x` defines on an int32 operand of kind `kind`.
pub(in crate::aot::residual) fn complement(kind: &Val) -> Option<Val> {
    let row = NumberOperation::BitwiseNot(BitwiseNotOperation {
        destination: RESULT,
        source: Operand::register(LEFT),
    });
    row_kind(row, [operand_slot(kind, None), Slot::ANY])
}

/// `kind` where a row in `domain` defines it: an int32 row only an int32.
fn in_domain(domain: Domain, kind: Val) -> Option<Val> {
    match (domain, kind) {
        (Domain::Int32, kind @ Val::Int(_)) | (Domain::Float64, kind) => Some(kind),
        (Domain::Int32, _) => None,
    }
}

/// The kind the Math row `call` defines on operands of `kinds`: the row run over their words in its
/// domain, as the residual emits it (an Int's Number widened; ToInt32 for `Math.imul`).
pub(in crate::aot::residual) fn math(call: MathCall, kinds: &[Val]) -> Option<Val> {
    let word = |kind: &Val| match math_operands(call) {
        Domain::Int32 => int_value(
            kind.range()
                .filter(IntRange::fits_int32)
                .unwrap_or(IntRange::FULL),
        ),
        _ => AbstractValue::number(number_reals(kind)),
    };
    let words = kinds.iter().map(word).collect::<Vec<_>>();
    Some(
        match math_of_operands(&mut Abstract::default(), call, &words)? {
            (Domain::Int32, result) => Val::Int(int_range(result)),
            (_, result) => number_kind(result.reals()),
        },
    )
}
