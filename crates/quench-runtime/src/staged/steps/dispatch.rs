//! The dispatch of `step`: each `step_of` link runs the arms of one group of operations and hands the
//! rest to the next link, so each arm keeps its own `KIND` admission in a function of its own.
use super::*;
use super::calls::call_step_of;
use super::guards::guard_step_of;
use super::locals::inc_dec_local;
use super::registers::{REGISTER_KINDS, register_step_of};
use super::values::value_step_of;

/// The kinds of the named property operations (`property::property_step_of`).
const PROPERTY_KINDS: &[u16] = &[
    super::op_kind::GET_FIELD,
    super::op_kind::SET_FIELD,
    super::op_kind::STORE_FIELD,
    super::op_kind::FIELD_GET_HOST,
    super::op_kind::FIELD_ADD,
    super::op_kind::INDEX_GET_HOST,
];

/// The kinds of the keyed operations (`keyed_step_of`).
const KEYED_KINDS: &[u16] = &[
    super::op_kind::DELETE,
    super::op_kind::ELEMENT_READ,
    super::op_kind::ELEMENT_READ_OPERAND,
    super::op_kind::ELEMENT_WRITE,
];

/// The kinds of the generic operations (`generic::step_of`).
pub(super) const GENERIC_KINDS: &[u16] = &[
    super::op_kind::VOID,
    super::op_kind::UNARY,
    super::op_kind::PROPERTY_KEY,
    super::op_kind::EQUALITY,
    super::op_kind::BINARY,
    super::op_kind::COMPARE_JUMP,
];

/// The kinds of the call and return operations (`call_step_of`).
const CALL_KINDS: &[u16] = &[super::op_kind::CALL, super::op_kind::RETURN];

/// The kinds of the name operations (`names::step_of`).
const NAMES_KINDS: &[u16] = &[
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
];

/// The kinds of the tier guards and the back edge (`guard_step_of`).
pub(super) const GUARD_KINDS: &[u16] = &[
    super::op_kind::GUARD_IDENTITY,
    super::op_kind::GUARD_LIVE,
    super::op_kind::GUARD_REALM,
    super::op_kind::GUARD_DECLARED,
    super::op_kind::GUARD_PROTOTYPE,
    super::op_kind::GUARD_SHAPE,
    super::op_kind::GUARD_STORES,
    super::op_kind::BACK_EDGE,
];

/// Every kind `step_of` routes to a group above its value tail: the value tail runs only the others.
const ROUTED_KINDS: &[u16] = &[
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

/// Run `operation` on `frame`; its word or where control goes.
#[inline(always)]
pub fn step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Jump => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::JUMP]) } {
                Step::Control(frame.jump(stage))
            } else {
                unreachable!()
            }
        }
        Operation::JumpIf { register, taken } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::JUMP_IF]) } {
                jump_if(stage, frame, register, taken)
            } else {
                unreachable!()
            }
        }
        Operation::Throw { source } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::THROW]) } {
                raise_step(stage, frame, source)
            } else {
                unreachable!()
            }
        }
        rest => step_of_numeric::<KIND, _, _>(stage, frame, rest),
    }
}

/// The Number and local-increment arms of `step_of`, after its control arms.
#[inline(always)]
fn step_of_numeric<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Number(operation) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::NUMBER]) } {
                numeric::step(stage, frame, operation)
            } else {
                unreachable!()
            }
        }
        Operation::IncDecLocal {
            local,
            source,
            decrement,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::INC_DEC_LOCAL]) } {
                inc_dec_local(stage, frame, local, source, decrement)
            } else {
                unreachable!()
            }
        }
        rest => step_of_properties::<KIND, _, _>(stage, frame, rest),
    }
}

/// The named property and keyed arms of `step_of`.
#[inline(always)]
fn step_of_properties<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        property @ (Operation::GetField { .. }
        | Operation::SetField { .. }
        | Operation::StoreField { .. }
        | Operation::FieldGetHost { .. }
        | Operation::FieldAdd { .. }
        | Operation::IndexGetHost { .. }) => {
            if const { super::op_kind::admits(KIND, PROPERTY_KINDS) } {
                super::property::property_step_of::<KIND, _, _>(stage, frame, property)
            } else {
                unreachable!()
            }
        }
        keyed @ (Operation::Delete { .. }
        | Operation::ElementRead { .. }
        | Operation::ElementReadOperand { .. }
        | Operation::ElementWrite { .. }) => {
            if const { super::op_kind::admits(KIND, KEYED_KINDS) } {
                keyed_step_of::<KIND, _, _>(stage, frame, keyed)
            } else {
                unreachable!()
            }
        }
        rest => step_of_generic::<KIND, _, _>(stage, frame, rest),
    }
}

/// The generic arm of `step_of`: comparisons, binaries, unaries and `void`.
#[inline(always)]
fn step_of_generic<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        generic @ (Operation::Void { .. }
        | Operation::Unary { .. }
        | Operation::PropertyKey { .. }
        | Operation::Equality { .. }
        | Operation::Binary { .. }
        | Operation::CompareJump { .. }) => {
            if const { super::op_kind::admits(KIND, GENERIC_KINDS) } {
                super::generic::step_of::<KIND, _, _>(stage, frame, generic)
            } else {
                unreachable!()
            }
        }
        rest => step_of_wasm_jumps::<KIND, _, _>(stage, frame, rest),
    }
}

/// The Wasm i32 jump arms of `step_of`.
#[inline(always)]
fn step_of_wasm_jumps<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        #[cfg(not(stencil_build))]
        Operation::WasmJump(jump) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::WASM_JUMP]) } {
                super::wasm_jump::step(stage, frame, jump)
            } else {
                unreachable!()
            }
        }
        #[cfg(not(stencil_build))]
        Operation::BranchTable(table) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::BRANCH_TABLE]) } {
                super::wasm_jump::branch_table(stage, frame, table)
            } else {
                unreachable!()
            }
        }
        rest => step_of_calls::<KIND, _, _>(stage, frame, rest),
    }
}

/// The call, return and suspension arms of `step_of`.
#[inline(always)]
fn step_of_calls<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        call @ (Operation::Call(_) | Operation::Return { .. }) => {
            if const { super::op_kind::admits(KIND, CALL_KINDS) } {
                call_step_of::<KIND, _, _>(stage, frame, call)
            } else {
                unreachable!()
            }
        }
        #[cfg(not(stencil_build))]
        call @ Operation::Suspend { .. } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::SUSPEND]) } {
                call_step_of::<KIND, _, _>(stage, frame, call)
            } else {
                unreachable!()
            }
        }
        rest => step_of_registers::<KIND, _, _>(stage, frame, rest),
    }
}

/// The register arms of `step_of`: moves, constants, locals, `!`, `Nop` and the safepoint.
#[inline(always)]
fn step_of_registers<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        register @ (Operation::Move { .. }
        | Operation::LoadConst { .. }
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::LoadLocalChecked { .. }
        | Operation::StoreLocalChecked { .. }
        | Operation::InitializeLocal { .. }
        | Operation::LogicalNot { .. }
        | Operation::Safepoint { .. }
        | Operation::Nop) => {
            if const { super::op_kind::admits(KIND, REGISTER_KINDS) } {
                register_step_of::<KIND, _, _>(stage, frame, register)
            } else {
                unreachable!()
            }
        }
        rest => step_of_names::<KIND, _, _>(stage, frame, rest),
    }
}

/// The environment, global, capture, protocol and iteration arms of `step_of`.
#[inline(always)]
fn step_of_names<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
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
        | Operation::LoadName { .. }
        | Operation::Protocol { .. }
        | Operation::ForInNext { .. }
        | Operation::EnumeratedGet { .. }
        | Operation::SpreadCall { .. }
        | Operation::SuperCall { .. }
        | Operation::LoadCapture { .. }
        | Operation::StoreCapture { .. }
        | Operation::CloneEnv { .. }
        | Operation::IteratorCleanupPush { .. }
        | Operation::IteratorCleanupPop
        | Operation::SetFunctionName { .. }) => {
            if const { super::op_kind::admits(KIND, NAMES_KINDS) } {
                super::names::step_of::<KIND, _, _>(stage, frame, names)
            } else {
                unreachable!()
            }
        }
        rest => step_of_superinstructions::<KIND, _, _>(stage, frame, rest),
    }
}

/// The superinstruction arm of `step_of`.
#[inline(always)]
fn step_of_superinstructions<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        #[cfg(not(stencil_build))]
        Operation::SuperConstArrayObject2(pair) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::SUPER_CONST_ARRAY_OBJECT2]) } {
                super::superinstructions::step(stage, frame, pair)
            } else {
                unreachable!()
            }
        }
        rest => step_of_guards::<KIND, _, _>(stage, frame, rest),
    }
}

/// The tier guard and back edge arms of `step_of`.
#[inline(always)]
fn step_of_guards<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        guard @ (Operation::GuardIdentity { .. }
        | Operation::GuardLive
        | Operation::GuardRealm { .. }
        | Operation::GuardDeclared { .. }
        | Operation::GuardPrototype { .. }
        | Operation::GuardShape { .. }
        | Operation::GuardStores { .. }
        | Operation::BackEdge { .. }) => {
            if const { super::op_kind::admits(KIND, GUARD_KINDS) } {
                guard_step_of::<KIND, _, _>(stage, frame, guard)
            } else {
                unreachable!()
            }
        }
        rest => step_of_values::<KIND, _, _>(stage, frame, rest),
    }
}

/// The value tail of `step_of`: the operations `value_step_of` owns, where `KIND` is none of the others.
#[inline(always)]
fn step_of_values<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::outside(KIND, ROUTED_KINDS) } {
        value_step_of::<KIND, _, _>(stage, frame, operation)
    } else {
        unreachable!()
    }
}

/// `step_of` for any operation.
#[inline(always)]
pub fn step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// The control a frame answers (`Frame::raise`), or `Unresolved` where it answers none.
#[inline(always)]
fn suspended<W, C>(control: Option<C>) -> Step<W, C> {
    match control {
        Some(control) => Step::Control(control),
        None => Step::Unresolved,
    }
}

/// A delete or an element access: the keyed operations (`step`).
#[inline(always)]
pub(super) fn keyed_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Delete {
            destination,
            base,
            key,
            strict,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::DELETE]) } {
                super::delete::step(stage, frame, destination, [base, key], strict)
            } else {
                unreachable!()
            }
        }
        element => {
            if const { super::op_kind::outside(KIND, &[super::op_kind::DELETE]) } {
                super::element_rows::step_of::<KIND, _, _>(stage, frame, element)
            } else {
                unreachable!()
            }
        }
    }
}

/// `keyed_step_of` for any operation.
#[inline(always)]
fn keyed_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    keyed_step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `Throw` of register `source`: the frame's raise as its control, where the frame raises it; a frame
/// that does not leaves it to the general step.
#[inline(always)]
pub(super) fn raise_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> Step<S::Word, F::Control> {
    match frame.raise(stage, source) {
        Some(control) => Step::Control(control),
        None => Step::Unresolved,
    }
}

