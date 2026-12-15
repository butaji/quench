//! The facts of the Numbers and of the `Binary` operators an instruction defines.

use quench_edge::Lattice;
use super::*;
use crate::bytecode::Operand;
use crate::bytecode::OperandRef;
use crate::staged::NumberOperation;
use crate::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, ExtremeOperation,
    ImulOperation, IncDecOperation, MathOperation, RemainderOperation, ToNumericOperation,
    UnaryOperation,
};
use crate::vm::operations::binary_operator as op;

/// Whether a value's fact is a Number: the operand a Number operation reads as one.
fn is_numeric(fact: AotSlot) -> bool {
    fact.ty.is_subtype(Type::NUMBER)
}

/// The fact of a numeric operand: its register's, or the Number of its constant.
pub(super) fn operand_fact(scope: &Scope, state: &[AotSlot], operand: Operand) -> AotSlot {
    match operand.decode() {
        Some(OperandRef::Register(register)) => state[register.index()],
        Some(OperandRef::Constant(index)) => scope
            .constants
            .get(usize::from(index))
            .copied()
            .flatten()
            .map_or(AotSlot::UNKNOWN, AotSlot::number),
        _ => AotSlot::UNKNOWN,
    }
}

/// The fact of the Number a numeric operation defines, when its operands are Numbers: the operation of an
/// operand that is not one may run guest code or yield a string.
pub(super) fn number_value(scope: &Scope, state: &[AotSlot], number: NumberOperation) -> AotSlot {
    let operands = number_operands(scope, state, number);
    // An operand no value reaches yet (`Type::NEVER`, the type solve's bottom) is a Number among the
    // others: what reaches it later is joined in a later pass, and an operation over it defines none yet.
    if operands.iter().any(|fact| fact.ty == Type::NEVER)
        && operands.iter().all(|fact| is_numeric(*fact))
    {
        return AotSlot::of(Type::NEVER);
    }
    number_result(state, number, &operands)
}

/// The facts of the operands a Number operation reads, in operand order.
fn number_operands(scope: &Scope, state: &[AotSlot], number: NumberOperation) -> Vec<AotSlot> {
    let fact = |operand: Operand| operand_fact(scope, state, operand);
    match number {
        NumberOperation::Arithmetic(ArithmeticOperation { left, right, .. })
        | NumberOperation::Remainder(RemainderOperation { left, right, .. })
        | NumberOperation::Extreme(ExtremeOperation { left, right, .. })
        | NumberOperation::Bitwise(BitwiseOperation { left, right, .. })
        | NumberOperation::Imul(ImulOperation { left, right, .. }) => vec![fact(left), fact(right)],
        NumberOperation::Unary(UnaryOperation { source, .. })
        | NumberOperation::Math(MathOperation { source, .. })
        | NumberOperation::BitwiseNot(BitwiseNotOperation { source, .. }) => vec![fact(source)],
        NumberOperation::IncDec(IncDecOperation { source, .. })
        | NumberOperation::ToNumeric(ToNumericOperation { source, .. }) => {
            vec![state[source.index()]]
        }
        _ => Vec::new(),
    }
}

/// The fact a Number operation defines over operands that are all Numbers: a Number, an int32 for the
/// bitwise ones, or the source's own fact for a `ToNumeric`; unknown for any other operation.
fn number_result(state: &[AotSlot], number: NumberOperation, operands: &[AotSlot]) -> AotSlot {
    if !operands.iter().all(|fact| is_numeric(*fact)) {
        return AotSlot::UNKNOWN;
    }
    match number {
        NumberOperation::Arithmetic(ArithmeticOperation { .. })
        | NumberOperation::Remainder(RemainderOperation { .. })
        | NumberOperation::Extreme(ExtremeOperation { .. })
        | NumberOperation::Unary(UnaryOperation { .. })
        | NumberOperation::Math(MathOperation { .. })
        | NumberOperation::IncDec(IncDecOperation { .. }) => AotSlot::of(Type::NUMBER),
        // An exact (64-bit integer) bitwise of Numbers is an integer past int32's range.
        NumberOperation::Bitwise(BitwiseOperation {
            mode: ArithmeticMode::Exact,
            ..
        }) => AotSlot::of(Type::NUMBER),
        NumberOperation::Bitwise(BitwiseOperation { .. })
        | NumberOperation::Imul(ImulOperation { .. })
        | NumberOperation::BitwiseNot(BitwiseNotOperation { .. }) => AotSlot::of(Type::INT32),
        NumberOperation::ToNumeric(ToNumericOperation { source, .. }) => state[usize::from(source)],
        _ => AotSlot::UNKNOWN,
    }
}

/// The fact of what a `Binary` of `operator` defines: a comparison a Boolean whatever its operands; an
/// arithmetic, shift or bitwise operator over Numbers a Number (an int32 for the shifts and bitwise ones,
/// whose results ToInt32 makes); over anything else whatever its operands' coercion makes. An operand no
/// value reaches yet (the type solve's bottom) makes none either.
pub(super) fn binary_value(
    scope: &Scope,
    state: &[AotSlot],
    (left, right): (Operand, Operand),
    operator: u32,
) -> AotSlot {
    let (left, right) = (
        operand_fact(scope, state, left),
        operand_fact(scope, state, right),
    );
    if left.ty == Type::NEVER || right.ty == Type::NEVER {
        return if matches!(operator, op::In | op::Instanceof) {
            AotSlot::UNKNOWN
        } else {
            AotSlot::of(Type::NEVER)
        };
    }
    binary_operator_value(operator, left, right)
}

/// The fact of a `Binary` of `operator` over operands that no value leaves unreached.
fn binary_operator_value(operator: u32, left: AotSlot, right: AotSlot) -> AotSlot {
    let boolean = || AotSlot::of(Type::language(crate::ValueType::Boolean));
    // A Number operand makes the other's coercion a Number too: a BigInt beside it throws. With neither known a
    // Number, a numeric operator defines a Number or a BigInt, whatever valueOf the operands run.
    let numeric = |ty: Type| {
        if is_numeric(left) || is_numeric(right) {
            ty
        } else {
            ty.join(Type::language(crate::ValueType::BigInt))
        }
    };
    match operator {
        op::Equality
        | op::Inequality
        | op::StrictEquality
        | op::StrictInequality
        | op::LessThan
        | op::LessEqualThan
        | op::GreaterThan
        | op::GreaterEqualThan => boolean(),
        op::ShiftLeft | op::ShiftRight | op::BitwiseOR | op::BitwiseXOR | op::BitwiseAnd => {
            AotSlot::of(numeric(Type::INT32))
        }
        op::ShiftRightZeroFill
        | op::Subtraction
        | op::Multiplication
        | op::Division
        | op::Remainder => AotSlot::of(numeric(Type::NUMBER)),
        op::Addition if is_numeric(left) && is_numeric(right) => AotSlot::of(Type::NUMBER),
        _ => AotSlot::UNKNOWN,
    }
}
