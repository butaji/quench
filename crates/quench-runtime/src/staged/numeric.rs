//! Number x Number semantics over `Stage`/`Frame`, shared by the interpreter and native tiers.

use crate::staged::op_kind::KindGroup;
use super::row::admitted_arm;
use super::{AllocKind, CallKind, Frame, Stage, Step};
use crate::bytecode::{FieldLookup, Operand, Register};
#[cfg(not(stencil_build))]
use crate::vm::operations::binary_operator;
use crate::vm::operations::{
    BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB, BINARY_OP_FLOAT_DIV,
    BINARY_OP_FLOOR_REMAINDER, BINARY_OP_INT64_AND, BINARY_OP_INT64_OR, BINARY_OP_INT64_XOR,
    BINARY_OP_INT64_SHL, BINARY_OP_INT64_SHR,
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn binary_operator(self, op: NumberArithmetic) -> u32 {
        match (self, op) {
            (Self::Canonical, op) => op.code(),
            (Self::Exact, NumberArithmetic::Add) => BINARY_OP_EXACT_ADD,
            (Self::Exact, NumberArithmetic::Subtract) => BINARY_OP_EXACT_SUB,
            (Self::Exact, NumberArithmetic::Multiply) => BINARY_OP_EXACT_MUL,
            (Self::Exact, NumberArithmetic::Divide) => BINARY_OP_FLOAT_DIV,
        }
    }

    /// The bytecode binary operator code for bitwise `op` under this mode: `Exact` names the
    /// 64-bit integer operators with signed shift counts.
    #[cfg_attr(stencil_build, allow(dead_code))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn bitwise_operator(self, op: NumberBitwise) -> u32 {
        match (self, op) {
            (Self::Exact, NumberBitwise::And) => BINARY_OP_INT64_AND,
            (Self::Exact, NumberBitwise::Or) => BINARY_OP_INT64_OR,
            (Self::Exact, NumberBitwise::Xor) => BINARY_OP_INT64_XOR,
            (Self::Exact, NumberBitwise::ShiftLeft) => BINARY_OP_INT64_SHL,
            (Self::Exact, NumberBitwise::ShiftRightUnsigned) => BINARY_OP_INT64_SHR,
            (_, op) => op.code(),
        }
    }

    /// Decodes a bytecode binary operator code into its `NumberBitwise` and `ArithmeticMode`.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn bitwise_from_operator(operator: u32) -> Option<(NumberBitwise, Self)> {
        match operator {
            BINARY_OP_INT64_AND => Some((NumberBitwise::And, Self::Exact)),
            BINARY_OP_INT64_OR => Some((NumberBitwise::Or, Self::Exact)),
            BINARY_OP_INT64_XOR => Some((NumberBitwise::Xor, Self::Exact)),
            BINARY_OP_INT64_SHL => Some((NumberBitwise::ShiftLeft, Self::Exact)),
            BINARY_OP_INT64_SHR => Some((NumberBitwise::ShiftRightUnsigned, Self::Exact)),
            _ => match NumberBitwise::from_operator(operator) {
                Some(operation) => Some((operation, Self::Canonical)),
                None => None,
            },
        }
    }

    /// Decodes a bytecode binary operator code into its `NumberArithmetic` and `ArithmeticMode`.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

    /// Decodes a bytecode unary operator code into its `NumberUnary` and `ArithmeticMode`.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn unary_from_operator(operator: u32) -> Option<(NumberUnary, Self)> {
        if operator == crate::bytecode::UNARY_OP_EXACT_NEG {
            return Some((NumberUnary::Negate, Self::Exact));
        }
        match NumberUnary::from_operator(operator) {
            Some(operation) => Some((operation, Self::Canonical)),
            None => None,
        }
    }

    /// Decodes a unary instruction's opcode and immediate into its `NumberUnary` and `ArithmeticMode`.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn unary_from_js_instruction(op: crate::bytecode::Op, operator: u32) -> Option<(NumberUnary, Self)> {
        crate::staged::computes_unary(op)
            .then(|| Self::unary_from_operator(operator))
            .flatten()
    }
}

#[path = "numeric/frame.rs"]
mod frame;
pub use frame::{ArithFrame, NumberProof, NumericFrame, Proven};
#[path = "numeric/operation.rs"]
mod operation;
pub use operation::{
    ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, Ceiling, ExtremeOperation, ImulOperation,
    IncDecOperation, IntCaseOperation, MathOperation, NumberOperation, RelationOperation,
    RelationValueOperation, RemainderOperation, ToNumericOperation, UnaryOperation,
};
#[path = "numeric/arithmetic.rs"]
mod arithmetic;
#[path = "numeric/floating.rs"]
mod floating;
pub(super) use floating::Floating;
#[path = "numeric/shift.rs"]
pub mod shift;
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
pub(super) const fn increment_delta(is_decrement: bool) -> i32 {
    if is_decrement { -1 } else { 1 }
}

/// `++`/`--` of a Number operand, staying an integer while the result fits; `None` for any
/// other operand, whose conversion may run guest code or allocate.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn number_increment(input: crate::Value, is_decrement: bool) -> Option<crate::Value> {
    let delta = increment_delta(is_decrement);
    if let Some(integer) = input.as_int() {
        let next = integer.checked_add(delta);
        return Some(match next {
            Some(next) => crate::Value::integer(next),
            None => {
                std::hint::cold_path();
                crate::Value::overflowed_integer(f64::from(integer) + f64::from(delta))
            }
        });
    }
    input
        .as_number()
        .map(|number| crate::Value::number(number + f64::from(delta)))
}

/// Entering the Number family proves nothing about its inner variant.
/// Keep the projection's binding time, but start with every numeric kind.
struct Nested<Outer>(core::marker::PhantomData<Outer>);

impl<Outer: KindGroup> KindGroup for Nested<Outer> {
    const MASK: u128 = kind::Any_::MASK;
    const OUTLINE_ARMS: bool = Outer::OUTLINE_ARMS;
}

/// Run the Number `operation` on `frame`; its word, or `Unresolved` where it left.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step<OUTER: KindGroup, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    let operation = operation.exact_from(|operand| frame.integer_input(operand));
    #[cfg(not(stencil_build))]
    let operation = frame.number_by_facts(operation);
    step_of::<Nested<OUTER>, S, F>(stage, frame, operation)
}

/// The `NumberOperation` variants as kind groups, for `step_of`'s compile-time choice of arm: `Any_` runs every arm.
/// Each variant is one bit, as an operation kind is (`op_kind::KindGroup`).
pub mod kind {
    pub use crate::staged::op_kind::Any_;
    use crate::staged::op_kind::KindGroup;

    /// One numeric kind, as the bit of its number.
    macro_rules! number_kinds {
        ($($name:ident = $bit:literal),* $(,)?) => {$(
            pub struct $name;

            impl KindGroup for $name {
                const MASK: u128 = 1 << $bit;
            }
        )*};
    }
    number_kinds!(
        Arithmetic_ = 1,
        RelationValue_ = 3,
        Bitwise_ = 4,
        Remainder_ = 5,
        Relation_ = 2,
        IncDec_ = 6,
        BitwiseNot_ = 7,
        ToNumeric_ = 8,
        Unary_ = 9,
        Math_ = 10,
        Extreme_ = 11,
        Imul_ = 12,
        IntCase_ = 13,
    );
}

/// `step` where the caller knows the operation's variant `KIND` (`kind`) at compile time: every other arm is
/// unresolved in a `const` test, which rustc drops before code generation, so a stencil row instantiates only its
/// own arm. `kind::Any_` is `step`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_of<KIND: KindGroup, S: NumericStage, F: ArithFrame<S>>(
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

/// The two-operand Number operations (`step_of`'s first route); every other operation falls through to `unary_step`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn binary_step<KIND: KindGroup, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    match operation {
        NumberOperation::Arithmetic(op) => {
            admitted_arm!(KIND, kind::Arithmetic_, arithmetic(stage, frame, op))
        }
        NumberOperation::Relation(op) => {
            admitted_arm!(KIND, kind::Relation_, relation(stage, frame, op))
        }
        NumberOperation::RelationValue(op) => {
            admitted_arm!(KIND, kind::RelationValue_, relation_value(stage, frame, op))
        }
        NumberOperation::Bitwise(op) => {
            admitted_arm!(KIND, kind::Bitwise_, bitwise_value(stage, frame, op))
        }
        NumberOperation::Remainder(op) => {
            admitted_arm!(KIND, kind::Remainder_, remainder(stage, frame, op))
        }
        NumberOperation::Extreme(op) => {
            admitted_arm!(KIND, kind::Extreme_, extreme(stage, frame, op))
        }
        NumberOperation::Imul(op) => admitted_arm!(KIND, kind::Imul_, imul(stage, frame, op)),
        other => unary_step::<KIND, S, F>(stage, frame, other),
    }
}

/// The one-operand Number operations (`step_of`'s second route). The binary operations above never reach it, so
/// any other value is unresolved: the general path decides it exactly.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unary_step<KIND: KindGroup, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    match operation {
        NumberOperation::Mask { destination, source, ceiling, mask } => {
            admitted_arm!(KIND, kind::Bitwise_, bitwise::masked(stage, frame, destination, source, ceiling, mask))
        }
        NumberOperation::IncDec(op) => {
            admitted_arm!(KIND, kind::IncDec_, increment(stage, frame, op))
        }
        NumberOperation::BitwiseNot(op) => {
            admitted_arm!(KIND, kind::BitwiseNot_, bitwise_not(stage, frame, op))
        }
        NumberOperation::ToNumeric(op) => {
            admitted_arm!(KIND, kind::ToNumeric_, to_numeric(stage, frame, op))
        }
        NumberOperation::Unary(op) => {
            admitted_arm!(KIND, kind::Unary_, unary(stage, frame, op))
        }
        NumberOperation::Math(op) => admitted_arm!(KIND, kind::Math_, math(stage, frame, op)),
        NumberOperation::IntCase(op) => {
            admitted_arm!(KIND, kind::IntCase_, int_case(stage, frame, op))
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
    match *operation {
        NumberOperation::RelationValue(RelationValueOperation {
            destination,
            left,
            right,
            relation,
            ..
        }) if !relation.is_equality() => Some((destination, left, right, relation.code())),
        _ => operator_parts(operation),
    }
}

/// The parts of an operation that selects an operator: arithmetic, remainder and bitwise.
#[cfg(not(stencil_build))]
fn operator_parts(operation: &NumberOperation) -> Option<(Register, Operand, Operand, u32)> {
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
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests;
