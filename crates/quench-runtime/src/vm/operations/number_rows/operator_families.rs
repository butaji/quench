//! The Number operator families, each declared once: the enum of its operations, the stage method each
//! operation calls, and the operator codes and JavaScript symbols it denotes (the first code is its
//! `code`, the rest its aliases). `number_rows.rs` re-exports the enums; `operator_rows.rs` keys each
//! family's law by them, so a law and its enum cannot disagree. Standalone (no runtime dependency), so the
//! stencil build compiles it with `number_rows.rs`.

use super::operator_codes::{binary_operator, unary_operator};
use super::{NumberArithmeticStage, NumberBitwiseStage, NumberRelationStage, NumberUnaryStage};

/// The enum of a family, with its operator codes: `ALL`, `code`, `codes`, `symbols` and `from_operator`.
macro_rules! operator_family_impl {
    ($family:ident, [$($variant:ident => [$($module:ident :: $code:ident $symbol:literal),+]),+]) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum $family { $($variant),+ }

        impl $family {
            /// Every operation of the family, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The operator code the operation denotes first (`from_operator`'s inverse).
            #[inline]
            pub const fn code(self) -> u32 {
                self.codes()[0]
            }

            /// Every operator code the operation denotes, its first code first.
            pub const fn codes(self) -> &'static [u32] {
                match self {
                    $(Self::$variant => &[$($module::$code),+]),+
                }
            }

            /// The JavaScript symbols of the operation's codes, in the codes' order.
            pub const fn symbols(self) -> &'static [&'static str] {
                match self {
                    $(Self::$variant => &[$($symbol),+]),+
                }
            }

            /// The operation an operator code denotes, `None` for any other code.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub const fn from_operator(operator: u32) -> Option<Self> {
                match operator {
                    $($($module::$code)|+ => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

/// A family of two-operand operations: each variant names its stage method and its operator codes.
macro_rules! binary_family {
    ($family:ident: $stage:ident {
        $($variant:ident => $method:ident: [$($module:ident :: $code:ident $symbol:literal),+ $(,)?]),+ $(,)?
    }) => {
        operator_family_impl!($family, [$($variant => [$($module :: $code $symbol),+]),+]);

        impl $family {
            /// The operation on two operands, computed by the stage.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub fn apply<T, S: $stage<T>>(self, stage: &mut S, left: T, right: T) -> S::Output {
                match self {
                    $(Self::$variant => stage.$method(left, right)),+
                }
            }
        }
    };
}

/// A family of one-operand operations.
macro_rules! unary_family {
    ($family:ident: $stage:ident {
        $($variant:ident => $method:ident: [$($module:ident :: $code:ident $symbol:literal),+ $(,)?]),+ $(,)?
    }) => {
        operator_family_impl!($family, [$($variant => [$($module :: $code $symbol),+]),+]);

        impl $family {
            /// The operation on one operand, computed by the stage.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub fn apply<T, S: $stage<T>>(self, stage: &mut S, value: T) -> S::Output {
                match self {
                    $(Self::$variant => stage.$method(value)),+
                }
            }
        }
    };
}

binary_family! {
    NumberRelation: NumberRelationStage {
        Equal => equal: [binary_operator::Equality "==", binary_operator::StrictEquality "==="],
        NotEqual => not_equal: [binary_operator::Inequality "!=", binary_operator::StrictInequality "!=="],
        LessThan => less_than: [binary_operator::LessThan "<"],
        LessEqual => less_equal: [binary_operator::LessEqualThan "<="],
        GreaterThan => greater_than: [binary_operator::GreaterThan ">"],
        GreaterEqual => greater_equal: [binary_operator::GreaterEqualThan ">="],
    }
}

binary_family! {
    NumberArithmetic: NumberArithmeticStage {
        Add => add: [binary_operator::Addition "+"],
        Subtract => subtract: [binary_operator::Subtraction "-"],
        Multiply => multiply: [binary_operator::Multiplication "*"],
        Divide => divide: [binary_operator::Division "/"],
    }
}

binary_family! {
    NumberBitwise: NumberBitwiseStage {
        And => and: [binary_operator::BitwiseAnd "&"],
        Or => or: [binary_operator::BitwiseOR "|"],
        Xor => xor: [binary_operator::BitwiseXOR "^"],
        ShiftLeft => shift_left: [binary_operator::ShiftLeft "<<"],
        ShiftRight => shift_right: [binary_operator::ShiftRight ">>"],
        ShiftRightUnsigned => shift_right_unsigned: [binary_operator::ShiftRightZeroFill ">>>"],
    }
}

unary_family! {
    NumberUnary: NumberUnaryStage {
        Plus => plus: [unary_operator::UnaryPlus "+"],
        Negate => negate: [unary_operator::UnaryNegation "-"],
    }
}
