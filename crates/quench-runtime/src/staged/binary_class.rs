//! The class of a `Binary` operator as the Number operations name it (`vm::operations`): the arithmetic, the
//! bitwise, the remainder and the relation operators, and the rest (`in`, `instanceof`, string or BigInt operators).
//! A tier that makes a Number row reads its operator's class here; the staged `Operation::Binary` keeps the raw operator
//! for the VM's callout.

use crate::staged::ArithmeticMode;
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

/// The class of one `Binary` operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryClass {
    Arithmetic(NumberArithmetic),
    /// Exact integer/float arithmetic (`BINARY_OP_EXACT_*`, `BINARY_OP_FLOAT_DIV`).
    ExactArithmetic(NumberArithmetic),
    Bitwise(NumberBitwise),
    /// Exact 64-bit integer bitwise operators (`BINARY_OP_INT64_*`, Lua's).
    ExactBitwise(NumberBitwise),
    /// `%`, the staged Number remainder, in its mode: the canonical (JS) one or the floored integer one (Lua's).
    Remainder(ArithmeticMode),
    /// A relation as a value (`<`, `==`, ...): its own staged row, not an arithmetic one.
    Relation(NumberRelation),
    /// An operator no Number operation names.
    Other,
}

impl BinaryClass {
    /// The class of the binary operator `operator` (the `BinaryOperator` discriminant).
    pub fn of_operator(operator: u32) -> Self {
        match ArithmeticMode::from_operator(operator) {
            Some((op, ArithmeticMode::Canonical)) => Self::Arithmetic(op),
            Some((op, ArithmeticMode::Exact)) => Self::ExactArithmetic(op),
            None if operator == crate::vm::operations::binary_operator::Remainder => {
                Self::Remainder(ArithmeticMode::Canonical)
            }
            None if operator == crate::vm::operations::BINARY_OP_FLOOR_REMAINDER => {
                Self::Remainder(ArithmeticMode::Exact)
            }
            None => match ArithmeticMode::bitwise_from_operator(operator) {
                Some((op, ArithmeticMode::Canonical)) => Self::Bitwise(op),
                Some((op, ArithmeticMode::Exact)) => Self::ExactBitwise(op),
                None => NumberRelation::from_operator(operator).map_or(Self::Other, Self::Relation),
            },
        }
    }
}
