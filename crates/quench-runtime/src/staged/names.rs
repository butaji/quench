//! Name, environment and iteration access as staged rows: the environment local reads and
//! writes, the arguments length, the global-name store and `typeof`, and the iteration and
//! spread steps. Each is one definition every tier runs; what runs guest code or the host's
//! binding rules (the generic iterator protocol, a store's TDZ and constant checks) is a
//! `Frame` callout the frame answers or declines (`Frame::vm_step`).
use super::callout::defining;
use super::op_kind;
use super::{NumericFrame, NumericStage, Operation, Register, Step};

#[cfg(not(stencil_build))]
#[path = "names/decoders.rs"]
mod decoders;
#[path = "names/globals.rs"]
mod globals;
#[path = "names/locals.rs"]
mod locals;

#[cfg(not(stencil_build))]
pub(super) use decoders::decode;
#[cfg(not(stencil_build))]
pub use decoders::{GlobalLexicalAccess, global_lexical_access};
pub use globals::GlobalName;
pub use locals::LocalStep;
use globals::{
    global_lexical_load, global_lexical_store, global_typeof, global_write, load_name,
    set_function_name,
};
use locals::{
    argument_get, arguments_length, enumerated_get, for_in_next, iterator_cleanup_pop,
    iterator_cleanup_push, load_environment, store_environment,
};

/// An iteration or spread step the host makes by the interpreter's own definition
/// (`Vm::call_out`): the protocol runs guest code (`@@iterator`, `next`, `return`), so a
/// frame answers it with a callout; and the test of a receiver's constant fields, whose
/// answer is VM state (a cache entry), which a frame answers the same way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    /// The iterator of the operand (`GetIterator`).
    GetIterator,
    /// The for-in state over the operand's key snapshot (`ForInStart`).
    ForInStart,
    /// Close the iterator in the operand (`IteratorClose`).
    IteratorClose,
    /// Append `length` holes to the array operand, then the optional element operand, spread
    /// where `spread` (`AppendArray`).
    AppendArray { length: usize, spread: bool },
    /// `rest.length` (`get` false, `RestLength`) or `rest[key]` (`RestGet`) of a rest view
    /// (`Function::rest_view`): the values the activation kept past its first `fixed`
    /// parameters while the rest register (`rest`, the second operand) holds `undefined`,
    /// else the array there. A key no kept value answers makes the rest array, into `rest`.
    RestView {
        get: bool,
        fixed: usize,
        rest: Register,
    },
    /// Whether the operand, a base class constructor's fresh receiver at the run of leading
    /// constant fields its body defines first, already holds that run as its defines would
    /// leave it (`ConstantFieldsHeld`): its exact shape is the one the run's first define,
    /// through cache site `site`, found already holding its name (`Vm::constant_fields_held`).
    /// It reads one cache entry and a shape, runs no guest code and raises nothing.
    ConstantFieldsHeld { site: u16 },
    #[cfg(not(stencil_build))]
    /// A literal, template, closure or object-construction step (`protocol_literals`).
    Literal(super::protocol_literals::LiteralStep),
    #[cfg(not(stencil_build))]
    /// A class, private-name or function-naming step (`protocol_classes`).
    Class(super::protocol_classes::ClassStep),
    #[cfg(not(stencil_build))]
    /// A by-name, environment, string or iteration-cleanup step (`protocol_values`).
    Value(super::protocol_values::ValueStep),
    #[cfg(not(stencil_build))]
    /// An activation-variable step: a local, a `var` binding, TDZ, an argument (`protocol_owned`).
    Owned(super::protocol_owned::OwnedVarStep),
    #[cfg(not(stencil_build))]
    /// A Wasm GC, reference, table, memory-init, atomic or exception step (`protocol_wasm`).
    Wasm(super::protocol_wasm::WasmHostStep),
}

impl Protocol {
    /// Whether the step is an activation variable's (`Owned`: a local, a `var` binding or a TDZ of the running
    /// activation), resolves or deletes a name through its scope (`ResolveName`, `DeleteName`: a `with` object or
    /// a direct eval's binding of a resumed generator's window), or makes a closure over its environment at its
    /// binding site: the owner of the running activation makes it (`CallOut::names_activation`).
    #[cfg(not(stencil_build))]
    pub const fn names_activation(self) -> bool {
        use super::protocol_literals::LiteralStep;
        use super::protocol_values::ValueStep;
        matches!(
            self,
            Self::Owned(_)
                | Self::Value(ValueStep::ResolveName { .. } | ValueStep::DeleteName { .. })
                | Self::Literal(LiteralStep::Closure { .. })
        )
    }

    #[cfg(stencil_build)]
    pub const fn names_activation(self) -> bool {
        false
    }
}

#[cfg(not(stencil_build))]
/// The bits of a `CloneEnv`'s immediate that name its clone plan: an environment window's record
/// (`dispatch_fast::specialize_environment_window`) carries its register count above them.
pub(crate) const ENVIRONMENT_CLONE_PLAN_MASK: u32 = u16::MAX as u32;

/// The kinds the routes of `step_of` run: every name, environment and iteration row but the
/// delegated ones.
const ROUTED_KINDS: &[u16] = &[
    op_kind::LOAD_ENV_LOCAL,
    op_kind::STORE_ENV_LOCAL,
    op_kind::ARGUMENTS_LENGTH,
    op_kind::ARGUMENT_GET,
    op_kind::GLOBAL_TYPEOF,
    op_kind::SET_FUNCTION_NAME,
    op_kind::GLOBAL_WRITE,
    op_kind::GLOBAL_LEXICAL_LOAD,
    op_kind::GLOBAL_LEXICAL_STORE,
    op_kind::LOAD_NAME,
    op_kind::PROTOCOL,
    op_kind::FOR_IN_NEXT,
    op_kind::ENUMERATED_GET,
    op_kind::CLONE_ENV,
    op_kind::ITERATOR_CLEANUP_PUSH,
    op_kind::ITERATOR_CLEANUP_POP,
];

/// The kinds of the spread and super calls, and of the captures, which `delegated_step_of` routes.
const SPREAD_KINDS: &[u16] = &[op_kind::SPREAD_CALL, op_kind::SUPER_CALL];
const CAPTURE_KINDS: &[u16] = &[op_kind::LOAD_CAPTURE, op_kind::STORE_CAPTURE];

/// Runs `row` where a dispatcher instantiated for `KIND` admits the operation `OP`; elsewhere the
/// arm is unreachable.
#[inline(always)]
fn admitted<const KIND: u16, const OP: u16, T, B: FnOnce() -> T>(row: B) -> T {
    if const { op_kind::admits(KIND, &[OP]) } {
        row()
    } else {
        unreachable!()
    }
}

/// Run a name, environment or iteration `operation` on `frame`; `Unresolved` where the frame
/// has neither the row's own reading nor a host for its callout. The routes below hold each
/// opcode's arm once: an operation an arm does not name goes to the next route.
#[inline(always)]
pub(super) fn step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadEnvLocal { destination, slot } => {
            admitted::<KIND, { op_kind::LOAD_ENV_LOCAL }, _, _>(#[inline(always)] || {
                load_environment(stage, frame, destination, slot)
            })
        }
        Operation::StoreEnvLocal {
            source,
            slot,
            result,
            initialize,
        } => admitted::<KIND, { op_kind::STORE_ENV_LOCAL }, _, _>(#[inline(always)] || {
            store_environment(stage, frame, (source, slot, initialize), result)
        }),
        Operation::CloneEnv { plan } => {
            admitted::<KIND, { op_kind::CLONE_ENV }, _, _>(#[inline(always)] || {
                locals::by_host(stage, frame, LocalStep::Clone { plan }, (None, None))
            })
        }
        _ => arguments_step::<KIND, S, F>(stage, frame, operation),
    }
}

/// `step_of` for the arguments object's length and element reads.
#[inline(always)]
fn arguments_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::ArgumentsLength { destination, slot } => {
            admitted::<KIND, { op_kind::ARGUMENTS_LENGTH }, _, _>(#[inline(always)] || {
                arguments_length(stage, frame, destination, slot)
            })
        }
        Operation::ArgumentGet {
            destination,
            index,
            slot,
        } => admitted::<KIND, { op_kind::ARGUMENT_GET }, _, _>(#[inline(always)] || {
            argument_get(stage, frame, destination, index, slot)
        }),
        _ => global_step::<KIND, S, F>(stage, frame, operation),
    }
}

/// `step_of` for the global-name writes and reads of `typeof`, and of the function naming.
#[inline(always)]
fn global_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::GlobalTypeof {
            destination,
            atom,
            site,
        } => admitted::<KIND, { op_kind::GLOBAL_TYPEOF }, _, _>(#[inline(always)] || {
            global_typeof(stage, frame, destination, (atom, site))
        }),
        Operation::SetFunctionName {
            function,
            name,
            site,
        } => admitted::<KIND, { op_kind::SET_FUNCTION_NAME }, _, _>(#[inline(always)] || {
            set_function_name(stage, frame, function, (name, site))
        }),
        Operation::GlobalWrite {
            source,
            atom,
            site,
            initialize,
        } => admitted::<KIND, { op_kind::GLOBAL_WRITE }, _, _>(#[inline(always)] || {
            global_write(stage, frame, source, (atom, site, initialize))
        }),
        _ => lexical_step::<KIND, S, F>(stage, frame, operation),
    }
}

/// `step_of` for the script-top-level lexical accesses and the global-name read.
#[inline(always)]
fn lexical_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::GlobalLexicalLoad {
            destination,
            declaration,
            site,
        } => admitted::<KIND, { op_kind::GLOBAL_LEXICAL_LOAD }, _, _>(#[inline(always)] || {
            global_lexical_load(stage, frame, destination, (declaration, site))
        }),
        Operation::GlobalLexicalStore {
            source,
            declaration,
            site,
            initialize,
        } => admitted::<KIND, { op_kind::GLOBAL_LEXICAL_STORE }, _, _>(#[inline(always)] || {
            global_lexical_store(stage, frame, source, (declaration, site, initialize))
        }),
        Operation::LoadName {
            destination,
            atom,
            site,
            receiver,
            proof,
        } => admitted::<KIND, { op_kind::LOAD_NAME }, _, _>(#[inline(always)] || {
            load_name(stage, frame, (destination, receiver), (atom, site), proof)
        }),
        _ => protocol_step::<KIND, S, F>(stage, frame, operation),
    }
}

/// `step_of` for the protocol steps.
#[inline(always)]
fn protocol_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        // A frame's in-place rest read answers the value, which the row defines as every other
        // names row defines its own (`row_writes_result` holds for `RestLength` and `RestGet`).
        Operation::Protocol {
            step: Protocol::RestView { get, fixed, .. },
            destination: Some(destination),
            operands,
        } if let Some((value, fact)) = frame.rest_view(stage, get, fixed, operands[0]) => {
            admitted::<KIND, { op_kind::PROTOCOL }, _, _>(#[inline(always)] || {
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            })
        }
        Operation::Protocol {
            step,
            destination,
            operands,
        } => admitted::<KIND, { op_kind::PROTOCOL }, _, _>(#[inline(always)] || {
            let answer = frame.protocol(stage, step, operands);
            defining(stage, frame, answer, destination)
        }),
        _ => iteration_step::<KIND, S, F>(stage, frame, operation),
    }
}

/// `step_of` for the for-in and enumeration steps; the cleanup stack's route comes next.
#[inline(always)]
fn iteration_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::ForInNext { destination, state } => {
            admitted::<KIND, { op_kind::FOR_IN_NEXT }, _, _>(#[inline(always)] || {
                for_in_next(stage, frame, destination, state)
            })
        }
        Operation::EnumeratedGet {
            destination,
            state,
            base,
            key,
        } => admitted::<KIND, { op_kind::ENUMERATED_GET }, _, _>(#[inline(always)] || {
            enumerated_get(stage, frame, destination, [state, base, key])
        }),
        _ => cleanup_step::<KIND, S, F>(stage, frame, operation),
    }
}

/// `step_of` for the iterator cleanup stack; an operation no route names goes to the delegated
/// rows.
#[inline(always)]
fn cleanup_step<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::IteratorCleanupPush { iterator, done } => {
            admitted::<KIND, { op_kind::ITERATOR_CLEANUP_PUSH }, _, _>(#[inline(always)] || {
                iterator_cleanup_push(stage, frame, iterator, done)
            })
        }
        Operation::IteratorCleanupPop => {
            admitted::<KIND, { op_kind::ITERATOR_CLEANUP_POP }, _, _>(#[inline(always)] || {
                iterator_cleanup_pop(stage, frame)
            })
        }
        _ => {
            if const { op_kind::outside(KIND, ROUTED_KINDS) } {
                delegated_step_of::<KIND, S, F>(stage, frame, operation)
            } else {
                unreachable!()
            }
        }
    }
}

/// `step_of` for any operation.
#[inline(always)]
pub(super) fn step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_of::<{ op_kind::ANY }, S, F>(stage, frame, operation)
}

/// The spread, super and capture operations, which have modules of their own.
#[inline(always)]
fn delegated_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::SpreadCall { .. } | Operation::SuperCall { .. } => {
            if const { op_kind::admits(KIND, SPREAD_KINDS) } {
                super::spread::step_of::<KIND, _, _>(stage, frame, operation)
            } else {
                unreachable!()
            }
        }
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } => {
            if const { op_kind::admits(KIND, CAPTURE_KINDS) } {
                super::captures::step_of::<KIND, _, _>(stage, frame, operation)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { op_kind::outside(KIND, SPREAD_KINDS) && op_kind::outside(KIND, CAPTURE_KINDS) }
            {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// `delegated_step_of` for any operation.
#[inline(always)]
fn delegated_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    delegated_step_of::<{ op_kind::ANY }, S, F>(stage, frame, operation)
}

/// Define `destination` with a callout's word and fact.
#[inline(always)]
fn defined<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    read: Option<(S::Word, F::Fact)>,
) -> Step<S::Word, F::Control> {
    match read {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

#[cfg(test)]
mod tests;
