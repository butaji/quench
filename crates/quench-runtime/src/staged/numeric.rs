//! Number x Number semantics over `Stage`/`Frame`, shared by the interpreter and native tiers.

use super::{AllocKind, CallKind, Frame, Stage, Step};
use crate::bytecode::{FieldLookup, Operand, Register};
#[cfg(not(stencil_build))]
use crate::vm::operations::binary_operator;
use crate::vm::operations::{
    BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB, BINARY_OP_FLOAT_DIV,
    BINARY_OP_FLOOR_REMAINDER, BINARY_OP_INT64_AND, BINARY_OP_INT64_OR, BINARY_OP_INT64_XOR,
    CheckedInt32Stage, NumberArithmetic, NumberArithmeticStage, NumberBitwise, NumberF64Stage,
    NumberRelation, NumberUnary, PartialOrderStage, int32_bitwise_bits,
};

/// What the row established about a completed operand pair. An int32 operation
/// needs no feedback. A widened result can come from two int32s on overflow.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OperandObservation {
    Widened,
    GeneralComparison,
}

/// The representation both operands and the result of a Number operation have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Domain {
    Int32,
    Float64,
}

/// What an int32 operation does at an overflow or a negative zero.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overflow {
    /// Leave at the frame's miss edge.
    Exit,
    /// Keep the wrapping int32 result.
    Wrap,
    /// Continue as the binary64 result.
    Widen,
    /// A tier's range proof makes the exact int32 result fit: no overflow test, computed as `Wrap`.
    Impossible,
}

/// What an int32 product does at a zero whose sign is negative, which no int32 holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NegativeZero {
    /// Leave at the frame's miss edge.
    Exit,
    /// Keep the int32 zero: a tier that proved no consumer reads its sign, or that no operand
    /// pair makes one, selects it.
    Ignore,
}

/// Semantic boxing and overflow mode of an `ArithmeticOperation`: JS canonical vs exact-int/float.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArithmeticMode {
    Canonical,
    Exact,
}

impl ArithmeticMode {
    /// The bytecode binary operator code for `op` under this arithmetic mode.
    #[cfg_attr(stencil_build, allow(dead_code))]
    #[inline(always)]
    pub const fn binary_operator(self, op: NumberArithmetic) -> u32 {
        match (self, op) {
            (Self::Canonical, op) => op.binary_operator(),
            (Self::Exact, NumberArithmetic::Add) => BINARY_OP_EXACT_ADD,
            (Self::Exact, NumberArithmetic::Subtract) => BINARY_OP_EXACT_SUB,
            (Self::Exact, NumberArithmetic::Multiply) => BINARY_OP_EXACT_MUL,
            (Self::Exact, NumberArithmetic::Divide) => BINARY_OP_FLOAT_DIV,
        }
    }

    /// The bytecode binary operator code for bitwise `op` under this mode: `Exact` names the
    /// 64-bit integer operators, of which `&`, `|` and `^` have one.
    #[cfg_attr(stencil_build, allow(dead_code))]
    #[inline(always)]
    pub fn bitwise_operator(self, op: NumberBitwise) -> u32 {
        match (self, op) {
            (Self::Exact, NumberBitwise::And) => BINARY_OP_INT64_AND,
            (Self::Exact, NumberBitwise::Or) => BINARY_OP_INT64_OR,
            (Self::Exact, NumberBitwise::Xor) => BINARY_OP_INT64_XOR,
            (_, op) => op.binary_operator(),
        }
    }

    /// Decodes a bytecode binary operator code into its `NumberBitwise` and `ArithmeticMode`.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn bitwise_from_operator(operator: u32) -> Option<(NumberBitwise, Self)> {
        match operator {
            BINARY_OP_INT64_AND => Some((NumberBitwise::And, Self::Exact)),
            BINARY_OP_INT64_OR => Some((NumberBitwise::Or, Self::Exact)),
            BINARY_OP_INT64_XOR => Some((NumberBitwise::Xor, Self::Exact)),
            _ => {
                NumberBitwise::from_operator(operator).map(|operation| (operation, Self::Canonical))
            }
        }
    }

    /// Decodes a bytecode binary operator code into its `NumberArithmetic` and `ArithmeticMode`.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub const fn from_operator(operator: u32) -> Option<(NumberArithmetic, Self)> {
        match operator {
            x if x == binary_operator::Addition => Some((NumberArithmetic::Add, Self::Canonical)),
            x if x == binary_operator::Subtraction => {
                Some((NumberArithmetic::Subtract, Self::Canonical))
            }
            x if x == binary_operator::Multiplication => {
                Some((NumberArithmetic::Multiply, Self::Canonical))
            }
            x if x == binary_operator::Division => {
                Some((NumberArithmetic::Divide, Self::Canonical))
            }
            BINARY_OP_EXACT_ADD => Some((NumberArithmetic::Add, Self::Exact)),
            BINARY_OP_EXACT_SUB => Some((NumberArithmetic::Subtract, Self::Exact)),
            BINARY_OP_EXACT_MUL => Some((NumberArithmetic::Multiply, Self::Exact)),
            BINARY_OP_FLOAT_DIV => Some((NumberArithmetic::Divide, Self::Exact)),
            _ => None,
        }
    }
}

#[path = "numeric/frame.rs"]
mod frame;
pub use frame::{ArithFrame, NumberProof, NumericFrame, Proven};
#[path = "numeric/operation.rs"]
mod operation;
pub use operation::{
    ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, ExtremeOperation, ImulOperation,
    IncDecOperation, IntCaseOperation, MathOperation, NumberOperation, RelationOperation,
    RelationValueOperation, RemainderOperation, ToNumericOperation, UnaryOperation,
};
#[path = "numeric/arithmetic.rs"]
mod arithmetic;
#[path = "numeric/bitwise.rs"]
mod bitwise;
#[path = "numeric/comparison.rs"]
mod comparison;
#[cfg(not(stencil_build))]
#[path = "numeric/decode.rs"]
mod decode;
#[path = "numeric/int_arithmetic.rs"]
mod int_arithmetic;
#[path = "numeric/intrinsic.rs"]
mod intrinsic;
#[path = "numeric/operands.rs"]
mod operands;
#[path = "numeric/remainder.rs"]
mod remainder;
#[path = "numeric/switch.rs"]
mod switch;
#[path = "numeric/unary.rs"]
mod unary;

use arithmetic::arithmetic;
use bitwise::{bitwise_not, bitwise_value};
pub(super) use comparison::relation_holds;
use comparison::{relation, relation_value};
#[cfg(not(stencil_build))]
pub(crate) use decode::binary64_value;
#[cfg(not(stencil_build))]
pub use decode::{binary_operation, int32_binary_operation};
use int_arithmetic::{int_arithmetic_result, negative_zero};
use intrinsic::{extreme, imul, math};
pub(super) use operands::{bitwise_word, int32_word};
use operands::{both_tests, define_int, define_number, fast_int, operands};
use remainder::remainder;
use switch::int_case;
use unary::{general_unary, increment, to_numeric, unary};
#[path = "numeric/stage.rs"]
mod stage;
pub use stage::NumericStage;
#[path = "numeric/concrete.rs"]
mod concrete;

#[cfg(stencil_build)]
#[inline]
fn constant_number(_value: crate::Value) -> Option<f64> {
    None
}

/// The `++`/`--` step: one, negated for a decrement.
#[cfg(not(stencil_build))]
#[inline]
fn increment_delta(is_decrement: bool) -> f64 {
    if is_decrement { -1.0 } else { 1.0 }
}

/// `++`/`--` of a Number operand, staying an integer while the result fits; `None` for any
/// other operand, whose conversion may run guest code or allocate.
#[cfg(not(stencil_build))]
#[inline(always)]
pub fn number_increment(input: crate::Value, is_decrement: bool) -> Option<crate::Value> {
    if let Some(integer) = input.as_int() {
        let next = if is_decrement {
            integer.checked_sub(1)
        } else {
            integer.checked_add(1)
        };
        return Some(match next {
            Some(next) => crate::Value::integer(next),
            None => {
                std::hint::cold_path();
                crate::Value::overflowed_integer(f64::from(integer) + increment_delta(is_decrement))
            }
        });
    }
    input
        .as_number()
        .map(|number| crate::Value::number(number + increment_delta(is_decrement)))
}

/// Run the Number `operation` on `frame`; its word, or `Unresolved` where it left.
#[inline(always)]
pub(crate) fn step<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    let operation = frame.number_by_facts(operation);
    step_of::<{ kind::ANY }, S, F>(stage, frame, operation)
}

/// The `NumberOperation` variants as numbers, for `step_of`'s compile-time choice of arm: `ANY` runs every arm.
pub mod kind {
    pub const ANY: u8 = 0;
    pub const ARITHMETIC: u8 = 1;
    pub(crate) const RELATION: u8 = 2;
    pub const RELATION_VALUE: u8 = 3;
    pub const BITWISE: u8 = 4;
    pub const REMAINDER: u8 = 5;
    pub(crate) const INC_DEC: u8 = 6;
    pub(crate) const BITWISE_NOT: u8 = 7;
    pub(crate) const TO_NUMERIC: u8 = 8;
    pub const UNARY: u8 = 9;
    pub(crate) const MATH: u8 = 10;
    pub(crate) const EXTREME: u8 = 11;
    pub(crate) const IMUL: u8 = 12;
    pub(crate) const INT_CASE: u8 = 13;
}

/// `step` where the caller knows the operation's variant `KIND` (`kind`) at compile time: every other arm is
/// unresolved in a `const` test, which rustc drops before code generation, so a stencil row instantiates only its
/// own arm. `kind::ANY` is `step`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_of<const KIND: u8, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    // The general operator is decoded only once the words leave the row, so a decided row pays nothing for it.
    #[cfg(not(stencil_build))]
    let general = frame.general_operators().then_some(operation);
    #[cfg(stencil_build)]
    let general: Option<NumberOperation> = None;
    let step = binary_step::<KIND, S, F>(stage, frame, operation);
    match (general, step) {
        #[cfg(not(stencil_build))]
        (Some(operation), Step::Unresolved) => match binary_parts(&operation) {
            Some((destination, left, right, operator)) => {
                // `+` may concatenate (Storage), run ToPrimitive's valueOf/toString (Guest), and reads operand text.
                stage.call(CallKind::Guest);
                stage.heap_read();
                stage.allocate(AllocKind::Storage);
                let answer = frame.general_binary(
                    stage,
                    super::GeneralBinary {
                        operator,
                        left,
                        right,
                    },
                );
                super::callout::defining(stage, frame, answer, Some(destination))
            }
            None => Step::Unresolved,
        },
        (_, step) => step,
    }
}

/// The variant `KIND` names, run when `KIND` is `ANY` or `VARIANT`; `if const` leaves the other arms out of a stencil.
/// A macro, not a function taking a closure: a closure's body is a function of its own, which the optimizer keeps out
/// of line in a lane row, so the row's operands and kinds never reach the step (a proven loop step's `i++` ran 64 instructions out of line).
macro_rules! gated {
    ($kind:ident, $variant:expr, $step:expr) => {
        if const { $kind == kind::ANY || $kind == $variant } {
            $step
        } else {
            Step::Unresolved
        }
    };
}

/// The two-operand Number operations (`step_of`'s first route); every other operation falls through to `unary_step`.
#[inline(always)]
fn binary_step<const KIND: u8, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    match operation {
        NumberOperation::Arithmetic(op) => {
            gated!(KIND, kind::ARITHMETIC, arithmetic(stage, frame, op))
        }
        NumberOperation::Relation(op) => {
            gated!(KIND, kind::RELATION, relation(stage, frame, op))
        }
        NumberOperation::RelationValue(op) => {
            gated!(KIND, kind::RELATION_VALUE, relation_value(stage, frame, op))
        }
        NumberOperation::Bitwise(op) => {
            gated!(KIND, kind::BITWISE, bitwise_value(stage, frame, op))
        }
        NumberOperation::Remainder(op) => {
            gated!(KIND, kind::REMAINDER, remainder(stage, frame, op))
        }
        NumberOperation::Extreme(op) => {
            gated!(KIND, kind::EXTREME, extreme(stage, frame, op))
        }
        NumberOperation::Imul(op) => gated!(KIND, kind::IMUL, imul(stage, frame, op)),
        other => unary_step::<KIND, S, F>(stage, frame, other),
    }
}

/// The one-operand Number operations (`step_of`'s second route). The binary operations above never reach it, so
/// any other value is unresolved: the general path decides it exactly.
#[inline(always)]
fn unary_step<const KIND: u8, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    match operation {
        NumberOperation::IncDec(op) => {
            gated!(KIND, kind::INC_DEC, increment(stage, frame, op))
        }
        NumberOperation::BitwiseNot(op) => {
            gated!(KIND, kind::BITWISE_NOT, bitwise_not(stage, frame, op))
        }
        NumberOperation::ToNumeric(op) => {
            gated!(KIND, kind::TO_NUMERIC, to_numeric(stage, frame, op))
        }
        NumberOperation::Unary(op) => {
            gated!(KIND, kind::UNARY, unary(stage, frame, op))
        }
        NumberOperation::Math(op) => gated!(KIND, kind::MATH, math(stage, frame, op)),
        NumberOperation::IntCase(op) => {
            gated!(KIND, kind::INT_CASE, int_case(stage, frame, op))
        }
        NumberOperation::Arithmetic { .. } | NumberOperation::Relation { .. } |
        NumberOperation::RelationValue { .. } | NumberOperation::Bitwise { .. } |
        NumberOperation::Remainder { .. } | NumberOperation::Extreme { .. } |
        NumberOperation::Imul { .. } => Step::Unresolved,
    }
}

/// The destination, operands and operator of the VM's binary operator a Number operation is, which a frame takes
/// where the words do not decide it (`NumericFrame::general_binary`). `None` for an operation that is no binary
/// operator's. A relation's value is left out where it is `==` or `===`, which one relation names both of: the
/// `Binary` row of that record asks the VM for it.
#[cfg(not(stencil_build))]
fn remainder_operator(mode: ArithmeticMode) -> u32 {
    match mode {
        ArithmeticMode::Canonical => binary_operator::Remainder,
        ArithmeticMode::Exact => BINARY_OP_FLOOR_REMAINDER,
    }
}

#[cfg(not(stencil_build))]
#[cold]
#[inline(never)]
fn binary_parts(operation: &NumberOperation) -> Option<(Register, Operand, Operand, u32)> {
    Some(match *operation {
        NumberOperation::Arithmetic(ArithmeticOperation {
            destination,
            left,
            right,
            operation,
            mode,
            ..
        }) => (destination, left, right, mode.binary_operator(operation)),
        NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            mode,
            ..
        }) => (destination, left, right, remainder_operator(mode)),
        NumberOperation::Bitwise(BitwiseOperation {
            destination,
            left,
            right,
            operation,
            mode,
        }) => (destination, left, right, mode.bitwise_operator(operation)),
        NumberOperation::RelationValue(RelationValueOperation {
            destination,
            left,
            right,
            relation,
            ..
        }) if !relation.is_equality() => (destination, left, right, relation.binary_operator()),
        NumberOperation::Relation { .. } | NumberOperation::RelationValue { .. } |
        NumberOperation::IncDec { .. } | NumberOperation::Unary { .. } |
        NumberOperation::BitwiseNot { .. } | NumberOperation::ToNumeric { .. } |
        NumberOperation::Math { .. } | NumberOperation::Extreme { .. } |
        NumberOperation::Imul { .. } | NumberOperation::IntCase { .. } => return None,
    })
}

#[cfg(test)]
mod tests;
