//! The facts of the Numbers and of the `Binary` operators an instruction defines.

use quench_edge::Lattice;
use super::*;
use crate::bytecode::OperandRef;
use crate::bytecode::Operand;
use crate::staged::NumberOperation;
use crate::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, ExtremeOperation,
    ImulOperation, IncDecOperation, MathOperation, RemainderOperation, ToNumericOperation,
    UnaryOperation,
};
use crate::vm::operations::binary_operator as op;

/// Whether a value's fact is a Number: the operand a Number operation reads as one.
fn is_numeric(fact: Fact) -> bool {
    fact.ty.is_subtype(Type::NUMBER)
}

/// The fact of a numeric operand: its register's, or the Number of its constant.
pub(super) fn operand_fact(scope: &Scope, state: &[Fact], operand: Operand) -> Fact {
    match operand.decode() {
        Some(OperandRef::Register(register)) => state[usize::from(register)],
        Some(OperandRef::Constant(index)) => scope
            .constants
            .get(usize::from(index))
            .copied()
            .flatten()
            .map_or(Fact::UNKNOWN, Fact::number),
        _ => Fact::UNKNOWN,
    }
}

/// The fact of the Number a numeric operation defines, when its operands are Numbers: the operation of an
/// operand that is not one may run guest code or yield a string.
pub(super) fn number_value(scope: &Scope, state: &[Fact], number: NumberOperation) -> Fact {
    let operands = number_operands(scope, state, number);
    // An operand no value reaches yet (`Type::NEVER`, the type solve's bottom) is a Number among the
    // others: what reaches it later is joined in a later pass, and an operation over it defines none yet.
    if operands.iter().any(|fact| fact.ty == Type::NEVER)
        && operands.iter().all(|fact| is_numeric(*fact))
    {
        return Fact::of(Type::NEVER);
    }
    number_result(state, number, &operands)
}

/// The facts of the operands a Number operation reads, in operand order.
fn number_operands(scope: &Scope, state: &[Fact], number: NumberOperation) -> Vec<Fact> {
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
            vec![state[usize::from(source)]]
        }
        _ => Vec::new(),
    }
}

/// The fact a Number operation defines over operands that are all Numbers: a Number, an int32 for the
/// bitwise ones, or the source's own fact for a `ToNumeric`; unknown for any other operation.
fn number_result(state: &[Fact], number: NumberOperation, operands: &[Fact]) -> Fact {
    if !operands.iter().all(|fact| is_numeric(*fact)) {
        return Fact::UNKNOWN;
    }
    match number {
        NumberOperation::Arithmetic(ArithmeticOperation { .. })
        | NumberOperation::Remainder(RemainderOperation { .. })
        | NumberOperation::Extreme(ExtremeOperation { .. })
        | NumberOperation::Unary(UnaryOperation { .. })
        | NumberOperation::Math(MathOperation { .. })
        | NumberOperation::IncDec(IncDecOperation { .. }) => Fact::of(Type::NUMBER),
        // An exact (64-bit integer) bitwise of Numbers is an integer past int32's range.
        NumberOperation::Bitwise(BitwiseOperation {
            mode: ArithmeticMode::Exact,
            ..
        }) => Fact::of(Type::NUMBER),
        NumberOperation::Bitwise(BitwiseOperation { .. })
        | NumberOperation::Imul(ImulOperation { .. })
        | NumberOperation::BitwiseNot(BitwiseNotOperation { .. }) => Fact::of(Type::INT32),
        NumberOperation::ToNumeric(ToNumericOperation { source, .. }) => state[usize::from(source)],
        _ => Fact::UNKNOWN,
    }
}

/// The fact of what a `Binary` of `operator` defines: a comparison a Boolean whatever its operands; an
/// arithmetic, shift or bitwise operator over Numbers a Number (an int32 for the shifts and bitwise ones,
/// whose results ToInt32 makes); over anything else whatever its operands' coercion makes. An operand no
/// value reaches yet (the type solve's bottom) makes none either.
pub(super) fn binary_value(
    scope: &Scope,
    state: &[Fact],
    (left, right): (Operand, Operand),
    operator: u32,
) -> Fact {
    let (left, right) = (
        operand_fact(scope, state, left),
        operand_fact(scope, state, right),
    );
    if left.ty == Type::NEVER || right.ty == Type::NEVER {
        return if matches!(operator, op::In | op::Instanceof) {
            Fact::UNKNOWN
        } else {
            Fact::of(Type::NEVER)
        };
    }
    binary_operator_value(operator, left, right)
}

/// The fact of a `Binary` of `operator` over operands that no value leaves unreached.
fn binary_operator_value(operator: u32, left: Fact, right: Fact) -> Fact {
    let boolean = || Fact::of(Type::language(crate::ValueType::Boolean));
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
            Fact::of(numeric(Type::INT32))
        }
        op::ShiftRightZeroFill
        | op::Subtraction
        | op::Multiplication
        | op::Division
        | op::Remainder => Fact::of(numeric(Type::NUMBER)),
        op::Addition if is_numeric(left) && is_numeric(right) => Fact::of(Type::NUMBER),
        _ => Fact::UNKNOWN,
    }
}
