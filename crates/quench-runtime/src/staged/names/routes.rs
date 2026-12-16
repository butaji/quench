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
use op_kind::{KindGroup, route, kind_types::*};

/// Run a name, environment or iteration `operation` on `frame`; `Unresolved` where the frame
/// has neither the row's own reading nor a host for its callout. The routes below hold each
/// opcode's arm once: an operation an arm does not name goes to the next route.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn step_of<
    KIND: KindGroup,
    S: NumericStage + ArenaStage,
    F: NumericFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, LoadEnvLocal_, LoadEnvLocalFields { destination, slot } => load_environment(stage, frame, destination, slot));
    route!(KIND, operation, StoreEnvLocal_, StoreEnvLocalFields {
        source,
        slot,
        result,
        initialize,
    } => store_environment(stage, frame, (source, slot, initialize), result));
    route!(KIND, operation, ArgumentsLength_, ArgumentsLengthFields { destination, slot } => arguments_length(stage, frame, destination, slot));
    route!(KIND, operation, ArgumentGet_, ArgumentGetFields {
        destination,
        index,
        slot,
    } => argument_get(stage, frame, destination, index, slot));
    global_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the global-name writes and reads of `typeof`, and of the function naming.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn global_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, GlobalTypeof_, GlobalTypeofFields {
        destination,
        atom,
        site,
    } => global_typeof(stage, frame, destination, (atom, site)));
    route!(KIND, operation, SetFunctionName_, SetFunctionNameFields {
        function,
        name,
        site,
    } => set_function_name(stage, frame, function, (name, site)));
    route!(KIND, operation, GlobalWrite_, GlobalWriteFields {
        source,
        atom,
        site,
        initialize,
    } => global_write(stage, frame, source, (atom, site, initialize)));
    lexical_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the script-top-level lexical accesses and the global-name read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn lexical_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, GlobalLexicalLoad_, GlobalLexicalLoadFields {
        destination,
        declaration,
        site,
    } => global_lexical_load(stage, frame, destination, (declaration, site)));
    route!(KIND, operation, GlobalLexicalStore_, GlobalLexicalStoreFields {
        source,
        declaration,
        site,
        initialize,
    } => global_lexical_store(stage, frame, source, (declaration, site, initialize)));
    route!(KIND, operation, LoadName_, LoadNameFields {
        destination,
        atom,
        site,
        receiver,
        proof,
    } => load_name(stage, frame, (destination, receiver), (atom, site), proof));
    protocol_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the protocol steps and the callouts that name no register of their own.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn protocol_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    // A frame's in-place rest read answers the value, which the row defines as every other
    // names row defines its own (`row_writes_result` holds for `RestLength` and `RestGet`).
    route!(KIND, operation, Protocol_, ProtocolFields {
        step,
        destination,
        operands,
    } => {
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
        defining(stage, frame, answer, destination)
    });
    route!(KIND, operation, CloneEnv_, CloneEnvFields { plan } => by_host(stage, frame, LocalStep::Clone { plan }, (None, None)));
    iteration_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the for-in and enumeration steps; the cleanup stack's route comes next.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn iteration_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, ForInNext_, ForInNextFields { destination, state } => for_in_next(stage, frame, destination, state));
    route!(KIND, operation, EnumeratedGet_, EnumeratedGetFields {
        destination,
        state,
        base,
        key,
    } => enumerated_get(stage, frame, destination, [state, base, key]));
    cleanup_step::<KIND, S, F>(stage, frame, operation)
}

/// `step_of` for the iterator cleanup stack; an operation no route names goes to the delegated
/// rows.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn cleanup_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, IteratorCleanupPush_, IteratorCleanupPushFields { iterator, done } => iterator_cleanup_push(stage, frame, iterator, done));
    route!(KIND, operation, IteratorCleanupPop_, _ => iterator_cleanup_pop(stage, frame));
    delegated_step_of::<KIND, S, F>(stage, frame, operation)
}

/// The spread, super and capture operations, which have modules of their own. Where no route
/// admits the operation under `KIND`, it is `Unresolved`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        return super::super::spread::step_of(stage, frame, operation);
    }
    if const { op_kind::admits::<KIND, CaptureKinds_>() }
        && super::super::captures::is_capture_access_operation(Some(&operation))
    {
        return super::super::captures::step_of::<KIND, _, _>(stage, frame, operation);
    }
    Step::Unresolved
}
