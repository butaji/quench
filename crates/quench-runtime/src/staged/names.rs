//! Name, environment and iteration access as staged rows: the environment local reads and
//! writes, the arguments length, the global-name store and `typeof`, and the iteration and
//! spread steps. Each is one definition every tier runs; what runs guest code or the host's
//! binding rules (the generic iterator protocol, a store's TDZ and constant checks) is a
//! host step the frame answers or declines (`HostStepFrame::global_name`, `local_step`, `protocol`).
use crate::staged::op_kind::{KindGroup, kind_group};
use crate::staged::ArenaStage;
use super::callout::defining;
use super::op_kind;
use op_kind::{admitted, kind_types::*};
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
use globals::{
    global_lexical_load, global_lexical_store, global_typeof, global_write, load_name,
    set_function_name,
};
pub use locals::LocalStep;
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
    /// binding site: the owner of the running activation makes it (`LocalStep::names_activation`).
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
kind_group!(RoutedKinds_ = op_kind::kind_types::LoadEnvLocal_, op_kind::kind_types::StoreEnvLocal_, op_kind::kind_types::ArgumentsLength_, op_kind::kind_types::ArgumentGet_, op_kind::kind_types::GlobalTypeof_, op_kind::kind_types::SetFunctionName_, op_kind::kind_types::GlobalWrite_, op_kind::kind_types::GlobalLexicalLoad_, op_kind::kind_types::GlobalLexicalStore_, op_kind::kind_types::LoadName_, op_kind::kind_types::Protocol_, op_kind::kind_types::ForInNext_, op_kind::kind_types::EnumeratedGet_, op_kind::kind_types::CloneEnv_, op_kind::kind_types::IteratorCleanupPush_, op_kind::kind_types::IteratorCleanupPop_);

/// The kinds of the spread and super calls, which `delegated_step_of` routes; the captures' are `captures::CaptureKinds_`.
use super::captures::CaptureKinds_;
kind_group!(SpreadKinds_ = op_kind::kind_types::SpreadCall_, op_kind::kind_types::SuperCall_);

/// Run a name, environment or iteration `operation` on `frame`; `Unresolved` where the frame
/// has neither the row's own reading nor a host for its callout. The routes below hold each
/// opcode's arm once: an operation an arm does not name goes to the next route.
#[inline(always)]
pub(super) fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(LoadEnvLocalFields { destination, slot }) = admitted::<KIND, LoadEnvLocal_, _, _>(operation) {
        return load_environment(stage, frame, destination, slot);
    }
    if let Some(StoreEnvLocalFields { source, slot, result, initialize }) = admitted::<KIND, StoreEnvLocal_, _, _>(operation) {
        return store_environment(stage, frame, (source, slot, initialize), result);
    }
    if let Some(ArgumentsLengthFields { destination, slot }) = admitted::<KIND, ArgumentsLength_, _, _>(operation) {
        return arguments_length(stage, frame, destination, slot);
    }
    if let Some(ArgumentGetFields { destination, index, slot }) = admitted::<KIND, ArgumentGet_, _, _>(operation) {
        return argument_get(stage, frame, destination, index, slot);
    }
    global_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the global-name writes and reads of `typeof`, and of the function naming.
#[inline(always)]
fn global_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(GlobalTypeofFields { destination, atom, site }) = admitted::<KIND, GlobalTypeof_, _, _>(operation) {
        return global_typeof(stage, frame, destination, (atom, site));
    }
    if let Some(SetFunctionNameFields { function, name, site }) = admitted::<KIND, SetFunctionName_, _, _>(operation) {
        return set_function_name(stage, frame, function, (name, site));
    }
    if let Some(GlobalWriteFields { source, atom, site, initialize }) = admitted::<KIND, GlobalWrite_, _, _>(operation) {
        return global_write(stage, frame, source, (atom, site, initialize));
    }
    lexical_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the script-top-level lexical accesses and the global-name read.
#[inline(always)]
fn lexical_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(GlobalLexicalLoadFields { destination, declaration, site }) = admitted::<KIND, GlobalLexicalLoad_, _, _>(operation) {
        return global_lexical_load(stage, frame, destination, (declaration, site));
    }
    if let Some(GlobalLexicalStoreFields { source, declaration, site, initialize }) = admitted::<KIND, GlobalLexicalStore_, _, _>(operation) {
        return global_lexical_store(stage, frame, source, (declaration, site, initialize));
    }
    if let Some(LoadNameFields { destination, atom, site, receiver, proof }) = admitted::<KIND, LoadName_, _, _>(operation) {
        return load_name(stage, frame, (destination, receiver), (atom, site), proof);
    }
    protocol_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the protocol steps and the callouts that name no register of their own.
#[inline(always)]
fn protocol_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    // A frame's in-place rest read answers the value, which the row defines as every other
    // names row defines its own (`row_writes_result` holds for `RestLength` and `RestGet`).
    if let Some(ProtocolFields {
        step: Protocol::RestView { get, fixed, .. },
        destination: Some(destination),
        operands,
    }) = admitted::<KIND, Protocol_, _, _>(operation)
    {
        if let Some((value, fact)) = frame.rest_view(stage, get, fixed, operands[0]) {
            frame.write(stage, destination, value, fact);
            return Step::Value(value);
        }
    }
    if let Some(ProtocolFields { step, destination, operands }) = admitted::<KIND, Protocol_, _, _>(operation) {
        let answer = frame.protocol(stage, step, operands);
        return defining(stage, frame, answer, destination);
    }
    if let Some(CloneEnvFields { plan }) = admitted::<KIND, CloneEnv_, _, _>(operation) {
        return locals::by_host(stage, frame, LocalStep::Clone { plan }, (None, None));
    }
    iteration_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the for-in and enumeration steps; the cleanup stack's route comes next.
#[inline(always)]
fn iteration_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(ForInNextFields { destination, state }) = admitted::<KIND, ForInNext_, _, _>(operation) {
        return for_in_next(stage, frame, destination, state);
    }
    if let Some(EnumeratedGetFields { destination, state, base, key }) = admitted::<KIND, EnumeratedGet_, _, _>(operation) {
        return enumerated_get(stage, frame, destination, [state, base, key]);
    }
    cleanup_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the iterator cleanup stack; an operation no route names goes to the delegated
/// rows.
#[inline(always)]
fn cleanup_step<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(IteratorCleanupPushFields { iterator, done }) = admitted::<KIND, IteratorCleanupPush_, _, _>(operation) {
        return iterator_cleanup_push(stage, frame, iterator, done);
    }
    if admitted::<KIND, IteratorCleanupPop_, _, _>(operation).is_some() {
        return iterator_cleanup_pop(stage, frame);
    }
    delegated_step_of::<KIND, S, F>(stage, frame, operation)
}

/// The spread, super and capture operations, which have modules of their own. Where no route
/// admits the operation under `KIND`, it is `Unresolved`.
#[inline(always)]
fn delegated_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const { op_kind::admits::<KIND, SpreadKinds_>() }
        && matches!(operation, Operation::SpreadCall { .. } | Operation::SuperCall { .. })
    {
        return super::spread::step_of::<KIND, _, _>(stage, frame, operation);
    }
    if const { op_kind::admits::<KIND, CaptureKinds_>() }
        && matches!(operation, Operation::LoadCapture { .. } | Operation::StoreCapture { .. })
    {
        return super::captures::step_of::<KIND, _, _>(stage, frame, operation);
    }
    Step::Unresolved
}

/// Define `destination` with a callout's word and fact.
#[inline(always)]
fn defined<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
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
