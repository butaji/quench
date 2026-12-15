//! Typed admission for the name, environment and iteration rows.

use super::super::{ArenaStage, CallKind, NumericFrame, NumericStage, Operation, Step, op_kind};
use super::globals::{
    global_lexical_load, global_lexical_store, global_typeof, global_write, load_name,
    set_function_name,
};
use super::locals::{
    argument_get, arguments_length, by_host, enumerated_get, for_in_next, iterator_cleanup_pop,
    iterator_cleanup_push, load_environment, store_environment,
};
use super::{CaptureKinds_, LocalStep, Protocol, SpreadKinds_, defining};
use op_kind::{KindGroup, admitted, kind_types::*};

/// Run a name, environment or iteration `operation` on `frame`; `Unresolved` where the frame
/// has neither the row's own reading nor a host for its callout. The routes below hold each
/// opcode's arm once: an operation an arm does not name goes to the next route.
#[inline(always)]
pub(in crate::staged) fn step_of<
    KIND: KindGroup,
    S: NumericStage + ArenaStage,
    F: NumericFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(LoadEnvLocalFields { destination, slot }) =
        admitted::<KIND, LoadEnvLocal_, _, _>(operation)
    {
        return load_environment(stage, frame, destination, slot);
    }
    if let Some(StoreEnvLocalFields {
        source,
        slot,
        result,
        initialize,
    }) = admitted::<KIND, StoreEnvLocal_, _, _>(operation)
    {
        return store_environment(stage, frame, (source, slot, initialize), result);
    }
    if let Some(ArgumentsLengthFields { destination, slot }) =
        admitted::<KIND, ArgumentsLength_, _, _>(operation)
    {
        return arguments_length(stage, frame, destination, slot);
    }
    if let Some(ArgumentGetFields {
        destination,
        index,
        slot,
    }) = admitted::<KIND, ArgumentGet_, _, _>(operation)
    {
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
    if let Some(GlobalTypeofFields {
        destination,
        atom,
        site,
    }) = admitted::<KIND, GlobalTypeof_, _, _>(operation)
    {
        return global_typeof(stage, frame, destination, (atom, site));
    }
    if let Some(SetFunctionNameFields {
        function,
        name,
        site,
    }) = admitted::<KIND, SetFunctionName_, _, _>(operation)
    {
        return set_function_name(stage, frame, function, (name, site));
    }
    if let Some(GlobalWriteFields {
        source,
        atom,
        site,
        initialize,
    }) = admitted::<KIND, GlobalWrite_, _, _>(operation)
    {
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
    if let Some(GlobalLexicalLoadFields {
        destination,
        declaration,
        site,
    }) = admitted::<KIND, GlobalLexicalLoad_, _, _>(operation)
    {
        return global_lexical_load(stage, frame, destination, (declaration, site));
    }
    if let Some(GlobalLexicalStoreFields {
        source,
        declaration,
        site,
        initialize,
    }) = admitted::<KIND, GlobalLexicalStore_, _, _>(operation)
    {
        return global_lexical_store(stage, frame, source, (declaration, site, initialize));
    }
    if let Some(LoadNameFields {
        destination,
        atom,
        site,
        receiver,
        proof,
    }) = admitted::<KIND, LoadName_, _, _>(operation)
    {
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
        step,
        destination,
        operands,
    }) = admitted::<KIND, Protocol_, _, _>(operation)
    {
        if let (Protocol::RestView { get, fixed, .. }, Some(dst)) = (step, destination) {
            stage.heap_read();
            if let Some((value, fact)) = frame.rest_view(stage, get, fixed, operands[0]) {
                frame.write(stage, dst, value, fact);
                return Step::Value(value);
            }
        }
        stage.heap_read();
        stage.call(CallKind::Guest);
        let answer = frame.protocol(stage, step, operands);
        return defining(stage, frame, answer, destination);
    }
    if let Some(CloneEnvFields { plan }) = admitted::<KIND, CloneEnv_, _, _>(operation) {
        return by_host(stage, frame, LocalStep::Clone { plan }, (None, None));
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
    if let Some(ForInNextFields { destination, state }) =
        admitted::<KIND, ForInNext_, _, _>(operation)
    {
        return for_in_next(stage, frame, destination, state);
    }
    if let Some(EnumeratedGetFields {
        destination,
        state,
        base,
        key,
    }) = admitted::<KIND, EnumeratedGet_, _, _>(operation)
    {
        return enumerated_get(stage, frame, destination, [state, base, key]);
    }
    cleanup_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the iterator cleanup stack; an operation no route names goes to the delegated
/// rows.
#[inline(always)]
fn cleanup_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if let Some(IteratorCleanupPushFields { iterator, done }) =
        admitted::<KIND, IteratorCleanupPush_, _, _>(operation)
    {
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
fn delegated_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const { op_kind::admits::<KIND, SpreadKinds_>() }
        && matches!(
            operation,
            Operation::SpreadCall { .. } | Operation::SuperCall { .. }
        )
    {
        return super::super::spread::step_of::<KIND, _, _>(stage, frame, operation);
    }
    if const { op_kind::admits::<KIND, CaptureKinds_>() }
        && matches!(
            operation,
            Operation::LoadCapture { .. } | Operation::StoreCapture { .. }
        )
    {
        return super::super::captures::step_of::<KIND, _, _>(stage, frame, operation);
    }
    Step::Unresolved
}
