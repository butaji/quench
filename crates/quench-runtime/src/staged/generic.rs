//! Value steps whose words decide them: `void`, a string's own property key, and equality of
//! two words (`Operation::Void`, `PropertyKey`, `Equality`). A value these words do not decide
//! is the VM's exact step (a conversion that allocates, a string or BigInt comparison, guest
//! code), which the frame makes in place (`NumericFrame::general_binary`) or declines, so every tier shares
//! the one rule and the one boundary.

use crate::staged::op_kind::{KindGroup, route, kind_types::*};
use super::value::{Kind, is_kind};
use super::*;
use crate::Value;
#[cfg(not(stencil_build))]
use crate::bytecode::OperandKind;
use crate::vm::operations::equality_binary_operator;

#[path = "generic/predicate.rs"]
mod predicate;
pub use predicate::{decide, decide_value_equal};

#[cfg(not(stencil_build))]
/// Whether `operand` names a register or a program constant: the operands a `Binary` or an
/// `Equality` row reads (`NumericFrame::operand_word`).
pub(super) fn is_value_operand(operand: Operand) -> bool {
    matches!(
        operand.kind(),
        Some(OperandKind::Register | OperandKind::Constant)
    )
}

/// Run the value step `operation`; the other operations are `Unresolved`. A property key is a host step's
/// (`HostStepFrame::property_key`), the rest are the operator rows' (`operator_step_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: ArithFrame<S> + HostStepFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, PropertyKey_, PropertyKeyFields { destination, source } => property_key(stage, frame, destination, source));
    operator_step_of::<KIND, S, F>(stage, frame, operation)
}

/// The value steps a `Binary` or `Unary` row reaches (`step_arith`): `void`, an equality, a comparison jump and
/// the operator callouts, over the operator rows' frame capability alone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn operator_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, Void_, VoidFields { destination } => void(stage, frame, destination));
    route!(KIND, operation, Equality_, EqualityFields { destination, left, right, strict, negated } => predicate::equality(stage, frame, destination, [left, right], (strict, negated)));
    route!(KIND, operation, Unary_, fields => unary_step(stage, frame, fields));
    route!(KIND, operation, Binary_, fields => binary_row(stage, frame, fields));
    super::compare::step_of::<KIND, _, _>(stage, frame, operation)
}

/// The string conversion has its own primitive path before general unary dispatch.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unary_step<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: UnaryFields,
) -> Step<S::Word, F::Control> {
    let UnaryFields { destination, source, operator } = fields;
    #[cfg(not(stencil_build))]
    if operator == crate::bytecode::UNARY_ADD_OPERAND_STRING {
        return unary_add_string(stage, frame, destination, source, operator);
    }
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    stage.call(CallKind::Guest);
    let answer = frame.general_unary(stage, operator, source);
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// First try equality in the stored representation, then the frame's general operator.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn binary_row<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: BinaryFields,
) -> Step<S::Word, F::Control> {
    let BinaryFields { destination, left, right, operator } = fields;
    #[cfg(not(stencil_build))]
    if let comparison @ Comparison::ValueEquality { .. } = Comparison::of_operator(operator)
        && let Some(step) = super::compare::stored_equality(
            stage, frame, destination, [left, right], comparison,
        )
    {
        return step;
    }
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    stage.call(CallKind::Guest);
    let answer = frame.general_binary(stage, GeneralBinary { operator, left, right });
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// `UNARY_ADD_OPERAND_STRING` of a string chain: a Number, a string or a primitive that is not a heap
/// value is the operand itself; an object or symbol takes the VM's conversion.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    stage.call(CallKind::Guest);
    let answer = frame.general_unary(stage, operator, source);
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// The runtime test of a string chain's operand: a string, or a primitive other than a heap value,
/// passes; the frame's miss edge takes the rest.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn string_part_guard<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> Option<()> {
    let bits = frame.tagged(stage, source);
    let heap = is_kind(stage, bits, Kind::Heap);
    let string = is_kind(stage, bits, Kind::DirectString);
    let primitive = stage.not(heap);
    let itself = stage.either(primitive, string);
    let miss = frame.miss();
    stage.guard(itself, miss)
}

/// `undefined` into `destination`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn void<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    let (value, fact) = frame.constant(stage, Constant::UNDEFINED);
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// A direct string `source` is its own key; any other value is the VM's conversion.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn property_key<S: NumericStage, F: ArithFrame<S> + HostStepFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    let bits = frame.tagged(stage, source);
    let string = is_kind(stage, bits, Kind::DirectString);
    let mut converted = None;
    let key = stage.choose_leaving(
        string,
        #[inline(always)] |_| Some(bits),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || frame.fact(source),
    );
    frame.write(stage, destination, key, fact);
    Step::Value(key)
}

/// Whether `bits` is `null` or `undefined`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn nullish<S: NumericStage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let null = stage.eq_imm(bits, Value::NULL.to_bits());
    let undefined = stage.eq_imm(bits, Value::UNDEFINED.to_bits());
    stage.either(null, undefined)
}

/// Value equality step over register/operand pair (`BINARY_OP_VALUE_EQUAL` / `_NOT_EQUAL`).
#[allow(dead_code)]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_value_equality_of<const NEGATED: bool, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    operands: [Operand; 2],
) -> Step<S::Word, F::Control> {
    predicate::value_equality::<S, F, NEGATED>(stage, frame, destination, operands)
}
