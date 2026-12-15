//! The decode of a `Binary` operator into a Number operation, and the binary64 value of one. The operator tables
//! are the operations' own (`NumberArithmetic::from_operator` and its siblings).

use super::super::{Float64, Int32, NumberOf};
use super::*;
use crate::staged::demand::WrapProof;

#[inline(always)]
fn arithmetic_operation(
    operation: NumberArithmetic,
    mode: ArithmeticMode,
    destination: Register,
    [left, right]: [Operand; 2],
    domain: Domain,
    wrap: Option<WrapProof>,
) -> NumberOperation {
    let overflow = if wrap.is_some() {
        Overflow::Wrap
    } else if domain == Domain::Int32 || (mode == ArithmeticMode::Exact && operation.integral()) {
        Overflow::Exit
    } else {
        Overflow::Widen
    };
    let zero = if domain == Domain::Int32 && mode != ArithmeticMode::Exact {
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
pub fn binary_operation(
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
#[inline(always)]
fn bitwise_or_relation(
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
    NumberRelation::from_operator(operator).map(|relation| {
        NumberOperation::RelationValue(RelationValueOperation {
            destination,
            left,
            right,
            relation,
            domain: Domain::Float64,
            strict: crate::vm::operations::equality_operator(operator)
                .is_some_and(|(strict, _)| strict),
        })
    })
}

#[inline(always)]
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
#[inline(always)]
pub(crate) fn binary64_number<S: NumericStage>(
    stage: &mut S,
    operator: u32,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<(S::Word, bool)> {
    match binary_operation(operator, 0, Operand::register(0), Operand::register(1)) {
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
        _ => {
            let zero = stage.constant(0);
            let never = stage.ne_imm(zero, 0u64);
            stage.guard(never, miss)?;
            None
        }
    }
}

/// The Number `operator`'s row (`binary64_number`) boxed as `Value::number` boxes it (or `box_float` where
/// the row is exact): a construct plan's computed field (`plan_fields`) takes the operator from the Number
/// step's own decode, not a table of its own.
#[inline(always)]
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
                let wrap = proof.filter(|proof| proof.wraps() && op.operation.is_additive());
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
            Self::IncDec(op) => Self::IncDec(op.by_result(int32, truncated_sum)),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => self,
        }
    }
}

impl IncDecOperation {
    /// Updates select their overflow behavior from the result alone. The
    /// increment row checks the source representation when it reads it.
    #[inline]
    fn by_result(mut self, int32: impl Fn(Operand) -> bool, proof: Option<WrapProof>) -> Self {
        if proof.is_some_and(|proof| proof.wraps()) {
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
