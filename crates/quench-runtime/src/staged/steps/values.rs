//! The value-level operations of `step`: `this`, the callee, coercion, case indices, the `typeof`
//! forms, and the heap's name operations, each routed to its own owner.
use super::*;

/// The kinds of the value names: the environment, global and protocol operations `names::step_of` owns
/// among the values.
const VALUE_NAMES_KINDS: &[u16] = &[
    super::op_kind::LOAD_ENV_LOCAL,
    super::op_kind::STORE_ENV_LOCAL,
    super::op_kind::ARGUMENTS_LENGTH,
    super::op_kind::ARGUMENT_GET,
    super::op_kind::GLOBAL_TYPEOF,
    super::op_kind::GLOBAL_WRITE,
    super::op_kind::GLOBAL_LEXICAL_LOAD,
    super::op_kind::GLOBAL_LEXICAL_STORE,
    super::op_kind::PROTOCOL,
    super::op_kind::FOR_IN_NEXT,
    super::op_kind::ENUMERATED_GET,
];

/// Every kind `step_of` routes to a group above its value tail: the value tail runs only the others.
pub(super) const ROUTED_KINDS: &[u16] = &[
    super::op_kind::JUMP,
    super::op_kind::JUMP_IF,
    super::op_kind::THROW,
    super::op_kind::NUMBER,
    super::op_kind::GET_FIELD,
    super::op_kind::SET_FIELD,
    super::op_kind::STORE_FIELD,
    super::op_kind::FIELD_GET_HOST,
    super::op_kind::FIELD_ADD,
    super::op_kind::INDEX_GET_HOST,
    super::op_kind::DELETE,
    super::op_kind::ELEMENT_READ,
    super::op_kind::ELEMENT_READ_OPERAND,
    super::op_kind::ELEMENT_WRITE,
    super::op_kind::INC_DEC_LOCAL,
    super::op_kind::VOID,
    super::op_kind::UNARY,
    super::op_kind::PROPERTY_KEY,
    super::op_kind::EQUALITY,
    super::op_kind::BINARY,
    super::op_kind::COMPARE_JUMP,
    super::op_kind::CALL,
    super::op_kind::RETURN,
    super::op_kind::MOVE,
    super::op_kind::LOAD_CONST,
    super::op_kind::LOAD_LOCAL_PLAIN,
    super::op_kind::STORE_LOCAL_PLAIN,
    super::op_kind::LOAD_LOCAL_CHECKED,
    super::op_kind::STORE_LOCAL_CHECKED,
    super::op_kind::INITIALIZE_LOCAL,
    super::op_kind::LOGICAL_NOT,
    super::op_kind::SAFEPOINT,
    super::op_kind::NOP,
    super::op_kind::LOAD_ENV_LOCAL,
    super::op_kind::STORE_ENV_LOCAL,
    super::op_kind::ARGUMENTS_LENGTH,
    super::op_kind::ARGUMENT_GET,
    super::op_kind::GLOBAL_TYPEOF,
    super::op_kind::GLOBAL_WRITE,
    super::op_kind::GLOBAL_LEXICAL_LOAD,
    super::op_kind::GLOBAL_LEXICAL_STORE,
    super::op_kind::LOAD_NAME,
    super::op_kind::PROTOCOL,
    super::op_kind::FOR_IN_NEXT,
    super::op_kind::ENUMERATED_GET,
    super::op_kind::SPREAD_CALL,
    super::op_kind::SUPER_CALL,
    super::op_kind::LOAD_CAPTURE,
    super::op_kind::STORE_CAPTURE,
    super::op_kind::CLONE_ENV,
    super::op_kind::ITERATOR_CLEANUP_PUSH,
    super::op_kind::ITERATOR_CLEANUP_POP,
    super::op_kind::SET_FUNCTION_NAME,
    super::op_kind::GUARD_IDENTITY,
    super::op_kind::GUARD_LIVE,
    super::op_kind::GUARD_REALM,
    super::op_kind::GUARD_DECLARED,
    super::op_kind::GUARD_PROTOTYPE,
    super::op_kind::GUARD_SHAPE,
    super::op_kind::GUARD_STORES,
    super::op_kind::BACK_EDGE,
];

/// The kinds the heap owns: every value-level kind and the value names, where `KIND` is none of them.
const HEAP_OUTSIDE_KINDS: &[u16] = &[
    super::op_kind::REQUIRE_OBJECT_COERCIBLE,
    super::op_kind::LOAD_THIS,
    super::op_kind::LOAD_CALLEE,
    super::op_kind::STRING_CASE_INDEX,
    super::op_kind::REQUIRE_ITERATOR_RESULT,
    super::op_kind::TYPEOF_INDEX,
    super::op_kind::TYPEOF_TEST,
    super::op_kind::TYPEOF_STRING,
    super::op_kind::LOAD_ENV_LOCAL,
    super::op_kind::STORE_ENV_LOCAL,
    super::op_kind::ARGUMENTS_LENGTH,
    super::op_kind::ARGUMENT_GET,
    super::op_kind::GLOBAL_TYPEOF,
    super::op_kind::GLOBAL_WRITE,
    super::op_kind::GLOBAL_LEXICAL_LOAD,
    super::op_kind::GLOBAL_LEXICAL_STORE,
    super::op_kind::PROTOCOL,
    super::op_kind::FOR_IN_NEXT,
    super::op_kind::ENUMERATED_GET,
];

/// The value-level operations, then the heap's (`step`).
#[inline(always)]
pub(super) fn value_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::RequireObjectCoercible { register } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::REQUIRE_OBJECT_COERCIBLE]) } {
                require_object_coercible(stage, frame, register)
            } else {
                unreachable!()
            }
        }
        Operation::LoadThis { destination } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_THIS]) } {
                load_this(stage, frame, destination, frame.miss())
            } else {
                unreachable!()
            }
        }
        Operation::LoadCallee { destination } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_CALLEE]) } {
                load_callee(stage, frame, destination)
            } else {
                unreachable!()
            }
        }
        rest => value_case_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The case-index and iterator-result arms of `value_step_of`.
#[inline(always)]
fn value_case_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::StringCaseIndex {
            destination,
            source,
            start,
            count,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::STRING_CASE_INDEX]) } {
                string_case_index(stage, frame, destination, source, start, count)
            } else {
                unreachable!()
            }
        }
        Operation::RequireIteratorResult { register } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::REQUIRE_ITERATOR_RESULT]) } {
                super::iteration::require_iterator_result(stage, frame, register, frame.miss())
            } else {
                unreachable!()
            }
        }
        rest => value_typeof_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `typeof` index and test arms of `value_step_of`.
#[inline(always)]
fn value_typeof_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::TypeofIndex {
            destination,
            source,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::TYPEOF_INDEX]) } {
                super::control::typeof_index(stage, frame, destination, source)
            } else {
                unreachable!()
            }
        }
        Operation::TypeofTest {
            destination,
            source,
            index,
            negated,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::TYPEOF_TEST]) } {
                super::control::typeof_test(stage, frame, destination, source, index, negated)
            } else {
                unreachable!()
            }
        }
        rest => value_string_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `typeof` string arm of `value_step_of`, then the name and heap arms.
#[inline(always)]
fn value_string_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::TypeofString {
            destination,
            source,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::TYPEOF_STRING]) } {
                super::control::typeof_string(stage, frame, destination, source)
            } else {
                unreachable!()
            }
        }
        rest => value_heap_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The name arm of `value_step_of`, then the heap's catch-all.
#[inline(always)]
fn value_heap_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        names @ (Operation::LoadEnvLocal { .. }
        | Operation::StoreEnvLocal { .. }
        | Operation::ArgumentsLength { .. }
        | Operation::ArgumentGet { .. }
        | Operation::GlobalTypeof { .. }
        | Operation::GlobalWrite { .. }
        | Operation::GlobalLexicalLoad { .. }
        | Operation::GlobalLexicalStore { .. }
        | Operation::Protocol { .. }
        | Operation::ForInNext { .. }
        | Operation::EnumeratedGet { .. }) => {
            if const { super::op_kind::admits(KIND, VALUE_NAMES_KINDS) } {
                super::names::step_of::<KIND, _, _>(stage, frame, names)
            } else {
                unreachable!()
            }
        }
        heap => {
            if const { super::op_kind::outside(KIND, HEAP_OUTSIDE_KINDS) } {
                super::heap::heap_step_of::<KIND, _, _>(stage, frame, heap)
            } else {
                unreachable!()
            }
        }
    }
}

/// `value_step_of` for any operation.
#[inline(always)]
fn value_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    value_step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `StringCaseIndex`: the frame's case-table index of `source` among the constants `start..start + count`,
/// defined into `destination`; a frame with no case table leaves it to the general step.
#[inline(always)]
fn string_case_index<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    start: u32,
    count: u16,
) -> Step<S::Word, F::Control> {
    match frame.case_index(stage, source, start, count) {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

/// LoadCallee of `destination`: the frame's function word and fact; where the frame does not hold
/// it, leave at the miss edge, where the VM reads it.
#[inline(always)]
pub(super) fn load_callee<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    let Some((value, fact)) = frame.callee_value(stage) else {
        return Step::Unresolved;
    };
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// RequireObjectCoercible of `register`: its tagged word where it is neither `null` nor
/// `undefined`; those leave at the frame's miss edge.
#[inline(always)]
pub(super) fn require_object_coercible<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let value = frame.tagged(stage, register);
    let null = stage.eq_imm(value, crate::Value::NULL.to_bits());
    let undefined = stage.eq_imm(value, crate::Value::UNDEFINED.to_bits());
    let nullish = stage.either(null, undefined);
    match stage.guard_false(nullish, miss) {
        Some(()) => Step::Value(value),
        None => {
            frame.object_coercion_failed(stage, value);
            Step::Unresolved
        }
    }
}
