//! The parser's operator codes and the operator-code tables the Number rows derive from them: the
//! binary and unary operator modules, each relation, arithmetic and bitwise code, and the equality
//! code split. `number_rows.rs` re-exports them, so its paths are unchanged.

use super::*;

/// The parser's binary and unary operator codes, as an instruction's operator field holds them
/// (oxc's `BinaryOperator` and `UnaryOperator` discriminants), named as the parser names them.
/// Plain numbers, so the rows that build or test an operator field read them in the stencil build
/// too; `vm::operations` asserts each equals the parser's.
#[allow(non_upper_case_globals)]
pub mod binary_operator {
    pub const Equality: u32 = 0;
    pub const Inequality: u32 = 1;
    pub const StrictEquality: u32 = 2;
    pub const StrictInequality: u32 = 3;
    pub const LessThan: u32 = 4;
    pub const LessEqualThan: u32 = 5;
    pub const GreaterThan: u32 = 6;
    pub const GreaterEqualThan: u32 = 7;
    pub const Addition: u32 = 8;
    pub const Subtraction: u32 = 9;
    pub const Multiplication: u32 = 10;
    pub const Division: u32 = 11;
    pub const Remainder: u32 = 12;
    pub(crate) const Exponential: u32 = 13;
    pub const ShiftLeft: u32 = 14;
    pub const ShiftRight: u32 = 15;
    pub const ShiftRightZeroFill: u32 = 16;
    pub const BitwiseOR: u32 = 17;
    pub const BitwiseXOR: u32 = 18;
    pub const BitwiseAnd: u32 = 19;
    pub(crate) const In: u32 = 20;
    pub(crate) const Instanceof: u32 = 21;
}

pub const BINARY_OP_VALUE_EQUAL: u32 = 22;
pub const BINARY_OP_VALUE_NOT_EQUAL: u32 = 23;
pub const BINARY_OP_EXACT_ADD: u32 = 24;
pub const BINARY_OP_EXACT_SUB: u32 = 25;
pub const BINARY_OP_EXACT_MUL: u32 = 26;
pub const BINARY_OP_FLOAT_DIV: u32 = 27;
pub const BINARY_OP_FLOAT_POW: u32 = 28;
pub const BINARY_OP_FLOOR_DIVIDE: u32 = 29;
pub const BINARY_OP_FLOOR_REMAINDER: u32 = 30;
pub const BINARY_OP_CONCAT: u32 = 31;
pub const BINARY_OP_INT64_AND: u32 = 32;
pub const BINARY_OP_INT64_OR: u32 = 33;
pub const BINARY_OP_INT64_XOR: u32 = 34;
pub const BINARY_OP_INT64_SHL: u32 = 35;
pub const BINARY_OP_INT64_SHR: u32 = 36;
pub const LAST_BINARY_OPERATOR: u32 = BINARY_OP_INT64_SHR;

/// The unary operator codes (`binary_operator`'s).
#[allow(non_upper_case_globals)]
pub mod unary_operator {
    pub const UnaryPlus: u32 = 0;
    pub const UnaryNegation: u32 = 1;
    pub const LogicalNot: u32 = 2;
    pub const BitwiseNot: u32 = 3;
    pub const Typeof: u32 = 4;
    pub const Void: u32 = 5;
    pub const Delete: u32 = 6;
}

/// The relations' operator codes: the first of each group (`Equal` and `NotEqual` name two operators each,
/// `==` and `===`, so a caller that needs one of them must not ask), and the relation a code denotes.
macro_rules! number_relation_codes {
    ($($relation:ident => [$($operator:ident $symbol:literal),+ $(,)?], $stage_method:ident;)+) => {
        impl NumberRelation {
            #[inline]
            pub fn binary_operator(self) -> u32 {
                match self {
                    $(Self::$relation => [$(binary_operator::$operator),+][0],)+
                }
            }

            #[inline(always)]
            pub fn from_operator(op: u32) -> Option<Self> {
                $(
                    if $(op == binary_operator::$operator)||+ {
                        return Some(Self::$relation);
                    }
                )+
                None
            }
        }
    };
}
number_relation_rows!(number_relation_codes);

/// The arithmetic operations' operator codes, both ways.
macro_rules! number_arithmetic_codes {
    ($($operation:ident => $operator:ident, $stage_method:ident, $specialized_instruction:ident, $symbol:tt, $float:ident, $checked:ident, $overflow:ident;)+) => {
        impl NumberArithmetic {
            /// The binary operator this arithmetic operation denotes (`from_operator`'s inverse).
            #[inline]
            pub const fn binary_operator(self) -> u32 {
                match self {
                    $(Self::$operation => binary_operator::$operator,)+
                }
            }

            #[inline(always)]
            pub fn from_operator(operator: u32) -> Option<Self> {
                $(
                    if operator == binary_operator::$operator {
                        return Some(Self::$operation);
                    }
                )+
                None
            }
        }
    };
}
number_arithmetic_rows!(number_arithmetic_codes);

impl NumberArithmetic {
    /// Addition and subtraction preserve the exact sum of any two int32 operands in binary64.
    pub const fn is_additive(self) -> bool {
        matches!(self, Self::Add | Self::Subtract)
    }

    /// Whether the result of two integers is an integer: all but a division.
    #[inline(always)]
    pub const fn integral(self) -> bool {
        !matches!(self, Self::Divide)
    }
}

/// The bitwise operations' operator codes, both ways.
macro_rules! number_bitwise_codes {
    ($($operation:ident => $operator:ident, $stage_method:ident, $symbol:literal;)+) => {
        impl NumberBitwise {
            /// The binary operator this bitwise operation denotes (`from_operator`'s inverse).
            #[inline]
            pub fn binary_operator(self) -> u32 {
                match self {
                    $(Self::$operation => binary_operator::$operator,)+
                }
            }

            #[inline]
            pub fn from_operator(operator: u32) -> Option<Self> {
                $(
                    if operator == binary_operator::$operator {
                        return Some(Self::$operation);
                    }
                )+
                None
            }
        }
    };
}
number_bitwise_rows!(number_bitwise_codes);

/// Whether an equality operator is strict and whether it is negated; `None` for any other.
#[inline(always)]
pub fn equality_operator(op: u32) -> Option<(bool, bool)> {
    const EQUALITY: u32 = binary_operator::Equality;
    // The four operators are consecutive from an aligned first, each negation right after
    // its test and the strict pair after the loose one, so two bits of the offset decide
    // them, with no table of branches.
    const NEGATED: u32 = binary_operator::Inequality - EQUALITY;
    const STRICT: u32 = binary_operator::StrictEquality - EQUALITY;
    const _: () = assert!(
        NEGATED == 1
            && STRICT == 2
            && binary_operator::StrictInequality - EQUALITY == STRICT | NEGATED
            && EQUALITY.is_multiple_of(STRICT << 1)
    );
    let offset = op.wrapping_sub(EQUALITY);
    (offset <= STRICT | NEGATED).then_some((offset & STRICT != 0, offset & NEGATED != 0))
}

/// The equality operator code of `(strict, negated)` (`equality_operator`'s inverse).
#[inline(always)]
pub fn equality_binary_operator(strict: bool, negated: bool) -> u32 {
    match (strict, negated) {
        (false, false) => binary_operator::Equality,
        (false, true) => binary_operator::Inequality,
        (true, false) => binary_operator::StrictEquality,
        (true, true) => binary_operator::StrictInequality,
    }
}
