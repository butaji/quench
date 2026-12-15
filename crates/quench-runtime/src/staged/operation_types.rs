//! The result types of the VM's general operators, as functions of the operator and the operand types
//! alone. The abstract frame (`abstract_arith`) and the AOT facts (`compile::aot_facts`) both answer
//! with these, so one type lattice gives the answer for an operation whatever reads it.

use crate::ValueType;
use crate::typed_ir::{Lattice, Type};
use crate::vm::operations::{binary_operator as op, unary_operator as unary};

/// A Number or a BigInt: what an arithmetic operator answers on primitives.
fn numeric() -> Type {
    Type::NUMBER.join(Type::language(ValueType::BigInt))
}

/// Whether no value of `ty` is of the language type `kind`.
fn lacks(ty: Type, kind: ValueType) -> bool {
    ty.retain_languages(Type::language(kind).language_bits().unwrap_or(0)) == Type::languages(0)
}

/// Whether the ToNumeric of a value of `ty` may be a BigInt: `ty` may hold a BigInt, or an object
/// or function whose conversion to a primitive may answer one. A Number, `null`, `undefined`, a
/// Boolean, a string or a symbol never converts to a BigInt.
fn may_be_bigint(ty: Type) -> bool {
    !lacks(ty, ValueType::BigInt)
        || !lacks(ty, ValueType::Object)
        || !lacks(ty, ValueType::Function)
}

/// What a numeric operator answers, one rule for every operator, given whether every one of its
/// operands may be a BigInt. A BigInt is the answer only where every operand may be one: a BigInt
/// beside a Number raises, so any other operand mix answers a Number (NaN included, which is no
/// int32 claim).
fn numeric_when(every_operand_may_be_bigint: bool) -> Type {
    if every_operand_may_be_bigint {
        numeric()
    } else {
        Type::NUMBER
    }
}

/// Whether a value of `ty` is a primitive whose conversion the solve knows: an immediate or a string.
pub(crate) fn primitive(ty: Type) -> bool {
    ty.is_subtype(Type::IMMEDIATE.join(Type::language(ValueType::String)))
}

/// What the VM's binary `operator` answers on operands of the types `operands`. An operand that is
/// not a primitive converts by its own code, so it is `Type::ANY` here (a caller that knows its
/// conversion, a Date's time value say, passes the type it converts to).
pub(crate) fn binary_result_type(operator: u32, operands: [Type; 2]) -> Type {
    let [left, right] = operands.map(|ty| match primitive(ty) {
        true => ty,
        false => Type::ANY,
    });
    let string = Type::language(ValueType::String);
    match operator {
        op::Equality..=op::GreaterEqualThan | op::In | op::Instanceof => {
            Type::language(ValueType::Boolean)
        }
        op::Addition if left.is_subtype(Type::NUMBER) && right.is_subtype(Type::NUMBER) => {
            Type::NUMBER
        }
        // A string operand makes `+` a concatenation, whatever the other converts to.
        op::Addition if left.is_subtype(string) || right.is_subtype(string) => string,
        // A string may be one operand: the answer is a string, or the numeric answer of the operands.
        op::Addition if !lacks(left, ValueType::String) || !lacks(right, ValueType::String) => {
            numeric_when(may_be_bigint(left) && may_be_bigint(right)).join(string)
        }
        op::ShiftRightZeroFill => Type::NUMBER,
        _ => numeric_when(may_be_bigint(left) && may_be_bigint(right)),
    }
}

/// What the VM's unary `operator` (an oxc `UnaryOperator`) answers on an operand of `operand`:
/// `!` and `delete` a Boolean, `typeof` a String, `void` `undefined`, `+` a Number, `-` and `~` a
/// Number, or a BigInt where the operand may be one.
pub(crate) fn unary_result_type(operator: u32, operand: Type) -> Type {
    match operator {
        unary::UnaryNegation | unary::BitwiseNot => numeric_when(may_be_bigint(operand)),
        unary::UnaryPlus => Type::NUMBER,
        unary::LogicalNot | unary::Delete => Type::language(ValueType::Boolean),
        unary::Typeof => Type::language(ValueType::String),
        _ => Type::language(ValueType::Undefined),
    }
}

/// What an increment or decrement of a value of `operand` answers: a Number, or a BigInt where the
/// operand may be one.
pub(crate) fn update_result_type(operand: Type) -> Type {
    numeric_when(may_be_bigint(operand))
}
