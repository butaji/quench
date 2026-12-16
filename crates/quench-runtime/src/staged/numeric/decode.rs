//! The decode of a `Binary` operator into a Number operation, and the binary64 value of one. The operator tables
//! are the operations' own (`NumberArithmetic::from_operator` and its siblings).

use super::super::{Float64, Int32, NumberOf};
use super::*;
use crate::staged::demand::WrapProof;

#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn arithmetic_operation(
    operation: NumberArithmetic,
    mode: ArithmeticMode,
    destination: Register,
    [left, right]: [Operand; 2],
    domain: Domain,
    wrap: Option<WrapProof>,
) -> NumberOperation {
    let overflow = if wrap.is_some() {
        Overflow::Wrap
    } else if matches!(domain, Domain::Int32)
        || (matches!(mode, ArithmeticMode::Exact) && operation.integral()) {
        Overflow::Exit
    } else {
        Overflow::Widen
    };
    let zero = if matches!(domain, Domain::Int32) && !matches!(mode, ArithmeticMode::Exact) {
        NegativeZero::Exit
    } else {
        NegativeZero::Ignore
    };
    NumberOperation::Arithmetic(ArithmeticOperation {
        destination,
        left,
        right,
        operation,
        domain,
        overflow,
        zero,
        mode,
    })
}

/// The Number operation a `Binary` of `operator` over `left` and `right` denotes, defining
/// `destination`: an arithmetic, a remainder, a bitwise or a relation. The decode cannot see the
/// operands' representations, so it names the widest domain (`Float64`; a bitwise is int32 by its
/// operator). `None` for any other operator (equality, `in`, `instanceof`): the VM's. The operator
/// tables are the operations' own (`NumberArithmetic::from_operator` and its siblings).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn binary_operation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    if let Some((operation, mode)) = ArithmeticMode::from_operator(operator) {
        return Some(arithmetic_operation(
            operation,
            mode,
            destination,
            [left, right],
            Domain::Float64,
            None,
        ));
    }
    if operator == binary_operator::Remainder || operator == BINARY_OP_FLOOR_REMAINDER {
        let mode = if operator == BINARY_OP_FLOOR_REMAINDER {
            ArithmeticMode::Exact
        } else {
            ArithmeticMode::Canonical
        };
        return Some(NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            domain: Domain::Float64,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
            mode,
        }));
    }
    bitwise_or_relation(operator, destination, left, right)
}

/// `binary_operation` of a bitwise or a relation operator; `None` for any other operator.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn bitwise_or_relation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    if let Some((operation, mode)) = ArithmeticMode::bitwise_from_operator(operator) {
        return Some(NumberOperation::Bitwise(BitwiseOperation {
            destination,
            left,
            right,
            operation,
            mode,
        }));
    }
    let Some(relation) = NumberRelation::from_operator(operator) else {
        return None;
    };
    Some(NumberOperation::RelationValue(RelationValueOperation {
        destination,
        left,
        right,
        relation,
        domain: Domain::Float64,
        strict: matches!(crate::vm::operations::equality_operator(operator), Some((true, _))),
    }))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn binary64_bitwise_value<S: NumericStage>(
    stage: &mut S,
    operation: NumberBitwise,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<S::Word> {
    let edge = quench_facts::fact_edge::FactEdge::core_check_debt();
    let (left, right) = (
        Int32::truncating(stage, left, miss, &edge)?,
        Int32::truncating(stage, right, miss, &edge)?,
    );
    let bits = stage.int_bitwise(operation, left.word(), right.word());
    // A zero-fill shift's result is a uint32; every other bitwise result an int32.
    Some(if operation == NumberBitwise::ShiftRightUnsigned {
        stage.u32_to_f64(bits)
    } else {
        stage.i32_to_f64(bits)
    })
}

/// The Number `operator`'s `binary_operation` row (an arithmetic, the remainder or a bitwise) computes of two
/// proved binary64s, as its binary64 word and whether the row is exact (boxed as `box_float`, not `box_number`).
/// A relation, or an operator with no Number row (`**`), leaves at `miss`. The unboxed core of `binary64_value`
/// and `binary64_value`: every binary64 Number value takes its composition here.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn binary64_number<S: NumericStage>(
    stage: &mut S,
    operator: u32,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<(S::Word, bool)> {
    match binary_operation(
        operator,
        Register::from_raw(0),
        Operand::register(Register::from_raw(0)),
        Operand::register(Register::from_raw(1)),
    ) {
        Some(NumberOperation::Arithmetic(ArithmeticOperation {
            operation, mode, ..
        })) => Some((
            stage.float_arithmetic(operation, left.word(), right.word()),
            mode == ArithmeticMode::Exact,
        )),
        Some(NumberOperation::Remainder(RemainderOperation {
            mode: ArithmeticMode::Canonical,
            ..
        })) => Some((stage.float_remainder(left.word(), right.word()), false)),
        Some(NumberOperation::Bitwise(BitwiseOperation {
            operation,
            mode: ArithmeticMode::Canonical,
            ..
        })) => Some((
            binary64_bitwise_value(stage, operation, left, right, miss)?,
            false,
        )),
        _ => binary64_miss(stage, miss),
    }
}

/// The fallback of [`binary64_number`]: an operator with no Number row leaves at `miss`, so the guard fails
/// on every run and the row yields nothing.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn binary64_miss<S: NumericStage>(stage: &mut S, miss: S::Miss) -> Option<(S::Word, bool)> {
    let zero = stage.constant(0);
    let never = stage.ne_imm(zero, 0u64);
    stage.guard(never, miss)?;
    None
}

/// The Number `operator`'s row (`binary64_number`) boxed as `Value::number` boxes it (or `box_float` where
/// the row is exact): a construct plan's computed field (`plan_fields`) takes the operator from the Number
/// step's own decode, not a table of its own.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn binary64_value<S: NumericStage>(
    stage: &mut S,
    operator: u32,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<S::Word> {
    let (number, exact) = binary64_number(stage, operator, left, right, miss)?;
    Some(if exact {
        stage.box_float(Float64::of_row(number))
    } else {
        stage.box_number(Float64::of_row(number))
    })
}


/// The decoded row, specialized by operand and destination representations.
/// A proven truncating use of an exact sum observes only its low word.
impl NumberOperation {
    #[inline]
    pub fn by_facts(self, int32: impl Fn(Operand) -> bool, proof: Option<WrapProof>) -> Self {
        let fits = |dst, left, right| {
            int32(Operand::register(dst)) && int32(left) && int32(right)
        };
        match self {
            Self::Arithmetic(op) if op.operation.integral() => {
                let wrap = proof.filter(|_| op.operation.is_additive());
                if wrap.is_none() && !fits(op.destination, op.left, op.right) {
                    return self;
                }
                arithmetic_operation(
                    op.operation, op.mode, op.destination, [op.left, op.right], Domain::Int32, wrap,
                )
            }
            Self::Remainder(mut op) if fits(op.destination, op.left, op.right) => {
                op.domain = Domain::Int32;
                Self::Remainder(op)
            }
            Self::IncDec(op) => Self::IncDec(op.by_result(int32, proof)),
            _ => self,
        }
    }
}

impl IncDecOperation {
    /// Updates select their overflow behavior from the result alone. The
    /// increment row checks the source representation when it reads it.
    #[inline]
    fn by_result(mut self, int32: impl Fn(Operand) -> bool, proof: Option<WrapProof>) -> Self {
        if proof.is_some() {
            self.overflow = Overflow::Wrap;
        } else if !int32(Operand::register(self.destination)) {
            self.overflow = Overflow::Widen;
        }
        self
    }
}

/// A lane whose input and result words are all int32 uses the same specialization.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn int32_binary_operation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    binary_operation(operator, destination, left, right).map(|op| op.by_facts(|_| true, None))
}
