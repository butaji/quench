//! Value steps whose words decide them: `void`, a string's own property key, and equality of
//! two words (`Operation::Void`, `PropertyKey`, `Equality`). A value these words do not decide
//! is the VM's exact step (a conversion that allocates, a string or BigInt comparison, guest
//! code), which the frame makes in place (`NumericFrame::general_binary`) or declines, so every tier shares
//! the one rule and the one boundary.

use super::value::is_direct_string;
#[cfg(not(stencil_build))]
use super::value::is_heap;
use super::*;
use crate::Value;
#[cfg(not(stencil_build))]
use crate::bytecode::OperandKind;
use crate::staged::numeric::IntCaseOperation;
use crate::vm::operations::equality_binary_operator;
#[cfg(not(stencil_build))]
use crate::vm::operations::equality_operator;

#[path = "generic/predicate.rs"]
mod predicate;
pub use predicate::{decide, decide_value_equal, number_strict_equal};

#[cfg(not(stencil_build))]
/// Whether `operand` names a register or a program constant: the operands a `Binary` or an
/// `Equality` row reads (`NumericFrame::operand_word`).
pub(super) fn is_value_operand(operand: Operand) -> bool {
    matches!(
        operand.kind(),
        Some(OperandKind::Register | OperandKind::Constant)
    )
}

#[cfg(not(stencil_build))]
impl<W, P> Operation<W, P> {
    #[cfg(not(stencil_build))]
    /// The `Binary`, `ToPropertyKey` and `JumpBinaryFalse` operations of `decode`; `None` where a `Binary`
    /// carries a result flag (`decode_completed` strips it first).
    #[inline(always)]
    pub fn decode_generic(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::ToPropertyKey => Self::PropertyKey {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            },
            Op::Binary => return Self::decode_binary(instruction),
            #[cfg(not(stencil_build))]
            Op::NumericAdd | Op::NumericMultiply => {
                return Self::decode_numeric_arithmetic(instruction);
            }
            Op::JumpBinaryFalse => Self::decode_compare(instruction),
            Op::IntCaseIndex => return Self::decode_int_case(instruction),
            _ => return None,
        })
    }

    #[cfg(not(stencil_build))]
    /// `IntCaseIndex`: the case slot of register `c` among the `b` dense int labels from `imm`.
    fn decode_int_case(instruction: WideInstruction) -> Option<Self> {
        let count = instruction.element_count();
        if count == 0 {
            return None;
        }
        let minimum = instruction.imm() as i32;
        let maximum = minimum.checked_add(i32::from(count) - 1)?;
        Some(Self::Number(NumberOperation::IntCase(IntCaseOperation {
            destination: instruction.result_register(),
            source: crate::bytecode::Operand::register(instruction.register_c()),
            minimum,
            maximum,
            count,
        })))
    }

    /// `Binary` over two registers: equality as its own row, any other operator the VM's.
    /// `NumericAdd` and `NumericMultiply`: the Number arithmetic of their own operator (`+` or `*`)
    /// over their two operands, which `Binary` decodes to the same operation (`decode_binary`). The
    /// opcode is its operator's (`specialized_numeric_op`), so the operator is the opcode's constant.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    fn decode_numeric_arithmetic(instruction: WideInstruction) -> Option<Self> {
        let own = match instruction.op() {
            Op::NumericAdd => oxc_ast::ast::BinaryOperator::Addition,
            _ => oxc_ast::ast::BinaryOperator::Multiplication,
        } as u32;
        Self::decode_binary_of(instruction, own)
    }

    /// `Binary`: an arithmetic, bitwise or relation operator as its Number operation
    /// (`numeric::binary_operation`), equality as its own row, and any other operator the VM's.
    /// Every operand kind decodes; whether a frame asks the VM for a record its words leave is
    /// the frame's (`NumericFrame::general_operators`), not the decode's.
    #[inline(always)]
    fn decode_binary(instruction: WideInstruction) -> Option<Self> {
        Self::decode_binary_of(instruction, instruction.binary_operator())
    }

    #[cfg(not(stencil_build))]
    /// `decode_binary` of `instruction` under `operator`.
    #[inline(always)]
    fn decode_binary_of(instruction: WideInstruction, operator: u32) -> Option<Self> {
        if instruction.result_flags() != 0 {
            return None;
        }
        let destination = instruction.result_register();
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        if let Some(number) = super::numeric::binary_operation(operator, destination, left, right) {
            return Some(Self::Number(number));
        }
        Some(
            Self::equality_of(instruction, operator).unwrap_or(Self::Binary {
                destination,
                left,
                right,
                operator,
            }),
        )
    }

    /// The Equality reading of an equality `Binary` (`==`, `!=`, `===`, `!==`): the row a tier steps where
    /// the Number relation `decode_binary` gives it leaves the operand pair (a test against `null`,
    /// `undefined`, a Boolean or an object). `None` for any other operator.
    #[inline(always)]
    pub fn decode_equality(instruction: WideInstruction) -> Option<Self> {
        Self::equality_of(instruction, instruction.binary_operator())
    }

    /// The Equality operation of `instruction` under equality `operator`; `None` for any other operator.
    #[inline(always)]
    fn equality_of(instruction: WideInstruction, operator: u32) -> Option<Self> {
        let (strict, negated) = equality_operator(operator)?;
        Some(Self::Equality {
            destination: instruction.result_register(),
            left: instruction.operand_b(),
            right: instruction.operand_c(),
            strict,
            negated,
        })
    }
}

/// Runs `row` where the dispatcher's kind `KIND` admits the row `ROW`; a kind that excludes the row never reaches it.
/// A macro for `numeric::gated`'s reason: a closure's body stays out of line, away from the row's facts.
macro_rules! admitted_row {
    ($kind:ident, $row:expr, $step:expr) => {
        if const { super::op_kind::admits($kind, &[$row]) } {
            $step
        } else {
            unreachable!()
        }
    };
}

/// Run the value step `operation`; the other operations are `Unresolved`. A property key is a host step's
/// (`HostStepFrame::property_key`), the rest are the operator rows' (`operator_step_of`).
#[inline(always)]
pub(super) fn step_of<const KIND: u16, S: NumericStage, F: ArithFrame<S> + HostStepFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::PropertyKey {
            destination,
            source,
        } => admitted_row!(KIND, super::op_kind::PROPERTY_KEY, {
            property_key(stage, frame, destination, source)
        }),
        rest => operator_step_of::<KIND, S, F>(stage, frame, rest),
    }
}

/// The value steps a `Binary` or `Unary` row reaches (`step_arith`): `void`, an equality, a comparison jump and
/// the operator callouts, over the operator rows' frame capability alone.
#[inline(always)]
pub(super) fn operator_step_of<const KIND: u16, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Void { destination } => {
            admitted_row!(KIND, super::op_kind::VOID, void(stage, frame, destination))
        }
        Operation::Equality {
            destination,
            left,
            right,
            strict,
            negated,
        } => admitted_row!(KIND, super::op_kind::EQUALITY, {
            equality(stage, frame, destination, [left, right], (strict, negated))
        }),
        Operation::CompareJump { .. } => {
            admitted_row!(KIND, super::op_kind::COMPARE_JUMP, {
                super::compare::step_of::<KIND, _, _>(stage, frame, operation)
            })
        }
        _ => callout_operator::<KIND, S, F>(stage, frame, operation),
    }
}

/// The `Binary` and `Unary` operator callouts where the frame takes general operators, and the string
/// operand of a unary `+`; every other operation is the kind's `unlisted` row.
#[inline(always)]
fn callout_operator<const KIND: u16, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        #[cfg(not(stencil_build))]
        Operation::Unary {
            destination,
            source,
            operator,
        } if operator == crate::bytecode::UNARY_ADD_OPERAND_STRING
            && const { super::op_kind::admits(KIND, &[super::op_kind::UNARY]) } =>
        {
            unary_add_string(stage, frame, destination, source, operator)
        }
        Operation::Binary {
            destination,
            left,
            right,
            operator,
        } if frame.general_operators() => {
            binary_row::<KIND, S, F>(stage, frame, destination, [left, right], operator)
        }
        Operation::Unary {
            destination,
            source,
            operator,
        } if frame.general_operators() => {
            unary_row::<KIND, S, F>(stage, frame, destination, source, operator)
        }
        _ => unlisted::<KIND, S, F>(),
    }
}

/// The VM's binary operator (`NumericFrame::general_binary`), as the `BINARY` row admits it.
#[inline(always)]
fn binary_row<const KIND: u16, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
    operator: u32,
) -> Step<S::Word, F::Control> {
    admitted_row!(KIND, super::op_kind::BINARY, {
        let answer = frame.general_binary(stage, GeneralBinary { operator, left, right });
        super::callout::defining(stage, frame, answer, Some(destination))
    })
}

/// The VM's unary operator (`Frame::general_unary`), as the `UNARY` row admits it.
#[inline(always)]
fn unary_row<const KIND: u16, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    operator: u32,
) -> Step<S::Word, F::Control> {
    admitted_row!(KIND, super::op_kind::UNARY, {
        let answer = frame.general_unary(stage, operator, source);
        super::callout::defining(stage, frame, answer, Some(destination))
    })
}

/// The row of an operation the kind's dispatch leaves to the VM: `Unresolved`, or unreachable where
/// the kind's own rows take it.
#[inline(always)]
fn unlisted<const KIND: u16, S: NumericStage, F: ArithFrame<S>>() -> Step<S::Word, F::Control> {
    if const {
        super::op_kind::outside(
            KIND,
            &[
                super::op_kind::VOID,
                super::op_kind::PROPERTY_KEY,
                super::op_kind::EQUALITY,
                super::op_kind::COMPARE_JUMP,
            ],
        )
    } {
        Step::Unresolved
    } else {
        unreachable!()
    }
}

/// `UNARY_ADD_OPERAND_STRING` of a string chain: a Number, a string or a primitive that is not a heap
/// value is the operand itself; an object or symbol takes the VM's conversion.
#[cfg(not(stencil_build))]
#[inline(always)]
fn unary_add_string<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    operator: u32,
) -> Step<S::Word, F::Control> {
    // A Number or a string its type proves: the part is the operand, with no test (rule 1).
    if frame.register_type(source).is_some_and(|ty| {
        ty.is_subtype(crate::typed_ir::Type::NUMBER)
            || ty.is_subtype(crate::typed_ir::Type::language(crate::ValueType::String))
    }) {
        return Step::Value(frame.move_register(stage, destination, source));
    }
    // An object its type proves is one takes the VM's conversion, with no test (rule 1).
    let object = frame
        .register_type(source)
        .is_some_and(|ty| ty.is_subtype(crate::typed_ir::Type::DIRECT_OBJECT_FAMILY));
    if !object && string_part_guard(stage, frame, source).is_some() {
        return Step::Value(frame.move_register(stage, destination, source));
    }
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    let answer = frame.general_unary(stage, operator, source);
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// The runtime test of a string chain's operand: a string, or a primitive other than a heap value,
/// passes; the frame's miss edge takes the rest.
#[cfg(not(stencil_build))]
#[inline(always)]
fn string_part_guard<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> Option<()> {
    let bits = frame.tagged(stage, source);
    let heap = is_heap(stage, bits);
    let string = is_direct_string(stage, bits);
    let primitive = stage.not(heap);
    let itself = stage.either(primitive, string);
    let miss = frame.miss();
    stage.guard(itself, miss)
}

/// `step_of` for any operation.
#[inline(always)]
pub(super) fn step<S: NumericStage, F: ArithFrame<S> + HostStepFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `undefined` into `destination`.
#[inline(always)]
fn void<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    let undefined = Constant {
        value: Value::UNDEFINED,
        ty: Type::UNDEFINED,
    };
    let (value, fact) = frame.constant(stage, undefined);
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// A direct string `source` is its own key; any other value is the VM's conversion.
#[inline(always)]
fn property_key<S: NumericStage, F: ArithFrame<S> + HostStepFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    let bits = frame.tagged(stage, source);
    let string = is_direct_string(stage, bits);
    let mut converted = None;
    let key = stage.choose_leaving(
        string,
        #[inline(always)] |_| Some(bits),
        #[inline(always)]
        |stage| {
            let (key, fact) = frame.property_key(stage, source)?;
            converted = Some(fact);
            Some(key)
        },
    );
    let Some(key) = key else {
        return Step::Unresolved;
    };
    let fact = converted.unwrap_or_else(
        #[inline(always)]
        || frame.fact(source),
    );
    frame.write(stage, destination, key, fact);
    Step::Value(key)
}

/// Whether `bits` is `null` or `undefined`.
#[inline(always)]
pub(super) fn nullish<S: NumericStage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let null = stage.eq_imm(bits, Value::NULL.to_bits());
    let undefined = stage.eq_imm(bits, Value::UNDEFINED.to_bits());
    stage.either(null, undefined)
}

/// The canonical boolean of the pair's equality, negated for `!=` and `!==`; the VM's where the
/// words do not decide it.
#[inline(always)]
fn equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
    (strict, negated): (bool, bool),
) -> Step<S::Word, F::Control> {
    let call = GeneralBinary {
        operator: equality_binary_operator(strict, negated),
        left,
        right,
    };
    let (Some(left_word), Some(right_word)) = (
        frame.operand_word(stage, left),
        frame.operand_word(stage, right),
    ) else {
        return equality_by_vm(stage, frame, destination, call);
    };
    let (decided, equal) = decide(stage, [left_word, right_word], strict);
    let result = if negated { stage.not(equal) } else { equal };
    let (decision, fact) = frame.boolean(stage, result);
    let Some(value) = decided_equality(stage, frame, (decided, decision), call) else {
        return Step::Unresolved;
    };
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// The word of an equality `decided` settles as `decision`; where it does not, the VM's equality, which
/// may leave (`None`).
#[inline(always)]
fn decided_equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (decided, decision): (S::Cond, S::Word),
    call: GeneralBinary,
) -> Option<S::Word> {
    stage.choose_leaving(
        decided,
        #[inline(always)] |_| Some(decision),
        #[inline(always)]
        |stage| frame.general_binary(stage, call).map(|(word, _)| word),
    )
}

/// An equality whose operands the words do not hold (a constant, a field or a local): the VM's
/// equality where the frame takes it.
#[inline(always)]
fn equality_by_vm<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    call: GeneralBinary,
) -> Step<S::Word, F::Control> {
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    let answer = frame.general_binary(stage, call);
    super::callout::defining(stage, frame, answer, Some(destination))
}
