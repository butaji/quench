//! The Number facts of one instruction: the fact an operand holds, and the result a numeric
//! operation over those operands defines.

use super::scope::Scope;
use super::value::Fact;
use crate::bytecode::{Operand, OperandKind};
use crate::staged::NumberOperation;
use crate::typed_ir::Type;

fn operand_fact(scope: &Scope, state: &[Fact], operand: Operand) -> Fact {
    match (operand.register_index(), operand.kind()) {
        (Some(register), _) => state[usize::from(register)],
        (None, Some(OperandKind::Constant)) => {
            scope.constants.get(usize::from(operand.payload())).copied().flatten().map_or(Fact::UNKNOWN, Fact::number)
        }
        _ => Fact::UNKNOWN,
    }
}

/// The fact of the Number a numeric operation defines, when its operands are Numbers: the
/// operation of an operand that is not one may run guest code or yield a string.
pub(super) fn number_value(scope: &Scope, state: &[Fact], number: NumberOperation) -> Fact {
    let fact = |operand: Operand| operand_fact(scope, state, operand);
    let operands = number_operands(number, &fact, |source| state[usize::from(source)]);
    // An operand no value reaches yet (`Type::NEVER`, the type solve's bottom) is a Number among the
    // others: what reaches it later is joined in a later pass, and an operation over it defines none yet.
    if !operands.iter().all(|fact| fact.ty != Type::NEVER) && operands.iter().all(|fact| fact.ty.is_subtype(Type::NUMBER)) {
        return Fact::of(Type::NEVER);
    }
    number_result(number, &fact, |source| state[usize::from(source)])
}

/// The operand facts a numeric operation reads, in order.
fn number_operands(number: NumberOperation, fact: &impl Fn(Operand) -> Fact, register: impl Fn(u16) -> Fact) -> Vec<Fact> {
    match number {
        NumberOperation::Arithmetic { left, right, .. } | NumberOperation::Remainder { left, right, .. } | NumberOperation::Extreme { left, right, .. }
        | NumberOperation::Bitwise { left, right, .. } | NumberOperation::Imul { left, right, .. } => vec![fact(left), fact(right)],
        NumberOperation::Unary { source, .. } | NumberOperation::Math { source, .. } | NumberOperation::BitwiseNot { source, .. } => vec![fact(source)],
        NumberOperation::IncDec { source, .. } | NumberOperation::ToNumeric { source, .. } => vec![register(source)],
        _ => Vec::new(),
    }
}

/// The fact a numeric operation over its operand facts defines.
fn number_result(number: NumberOperation, fact: &impl Fn(Operand) -> Fact, register: impl Fn(u16) -> Fact) -> Fact {
    let numeric = |fact: Fact| fact.ty.is_subtype(Type::NUMBER);
    let both = |left: Operand, right: Operand| numeric(fact(left)) && numeric(fact(right));
    let one = |source: Operand| numeric(fact(source));
    match number {
        NumberOperation::Arithmetic { left, right, .. } | NumberOperation::Remainder { left, right, .. } | NumberOperation::Extreme { left, right, .. }
            if both(left, right) => Fact::of(Type::NUMBER),
        NumberOperation::Bitwise { left, right, .. } | NumberOperation::Imul { left, right, .. } if both(left, right) => Fact::of(Type::INT32),
        NumberOperation::Unary { source, .. } | NumberOperation::Math { source, .. } if one(source) => Fact::of(Type::NUMBER),
        NumberOperation::BitwiseNot { source, .. } if one(source) => Fact::of(Type::INT32),
        NumberOperation::IncDec { source, .. } if numeric(register(source)) => Fact::of(Type::NUMBER),
        NumberOperation::ToNumeric { source, .. } if numeric(register(source)) => register(source),
        _ => Fact::UNKNOWN,
    }
}

/// The fact of a `Binary` of `operator`: a comparison a Boolean whatever its operands; a numeric
/// operator a Number (an Int32 for the shifts and bitwise ones, whose results ToInt32 makes).
pub(super) fn binary_value(scope: &Scope, state: &[Fact], (left, right): (Operand, Operand), operator: u32) -> Fact {
    use crate::vm::operations::binary_operator as op;
    let (left, right) = (operand_fact(scope, state, left), operand_fact(scope, state, right));
    if left.ty == Type::NEVER || right.ty == Type::NEVER {
        return if matches!(operator, op::In | op::Instanceof) { Fact::UNKNOWN } else { Fact::of(Type::NEVER) };
    }
    if comparison(operator) { return Fact::of(Type::language(crate::ValueType::Boolean)); }
    arithmetic(operator, left, right)
}

/// Whether `operator` compares its operands, defining a Boolean.
fn comparison(operator: u32) -> bool {
    use crate::vm::operations::binary_operator as op;
    matches!(operator, op::Equality | op::Inequality | op::StrictEquality | op::StrictInequality
        | op::LessThan | op::LessEqualThan | op::GreaterThan | op::GreaterEqualThan)
}

/// The fact a shift, bitwise or arithmetic operator over `left` and `right` defines.
fn arithmetic(operator: u32, left: Fact, right: Fact) -> Fact {
    use crate::vm::operations::binary_operator as op;
    let number = |fact: Fact| fact.ty.is_subtype(Type::NUMBER);
    // A Number operand makes the other's coercion a Number too: a BigInt beside it throws. With neither
    // known a Number, a numeric operator defines a Number or a BigInt, whatever valueOf the operands run.
    let numeric = |ty: Type| if number(left) || number(right) { ty } else { ty.join(Type::language(crate::ValueType::BigInt)) };
    match operator {
        op::ShiftLeft | op::ShiftRight | op::BitwiseOR | op::BitwiseXOR | op::BitwiseAnd => Fact::of(numeric(Type::INT32)),
        op::ShiftRightZeroFill | op::Subtraction | op::Multiplication | op::Division | op::Remainder => Fact::of(numeric(Type::NUMBER)),
        op::Addition if number(left) && number(right) => Fact::of(Type::NUMBER),
        _ => Fact::UNKNOWN,
    }
}
