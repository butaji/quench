//! The tier guards and the taken back edge of `step`: each proves a fact where it holds, and leaves
//! the row at its miss edge where it does not.
use super::*;
use crate::staged::op_kind::{KindGroup, admitted, kind_types::*};

/// `BackEdge` under `proof`: polls the interrupt flag, then counts the taken edge, run as its step. The
/// b-jit's jump stencils and the interpreter's loop edges (`dispatch_fast::loop_edge_step`) run it.
#[inline(always)]
pub fn step_back_edge_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    super::dispatch::step_of::<KIND, _, _>(stage, frame, Operation::BackEdge { proof })
}

/// A tier guard, or a taken back edge's poll and count (`step`): `Step::Value` where the proof holds,
/// `Step::Unresolved` where the row leaves.
#[inline(always)]
pub(super) fn guard_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    match guard_held_of::<KIND, S, F>(stage, frame, operation, miss) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// A declined guard and a kind outside the admitted set both leave the row.
#[inline(always)]
fn guard_held_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    if let Some(GuardIdentityFields { source, expected }) =
        admitted::<KIND, GuardIdentity_, _, _>(operation)
    {
        return super::guard::identity(stage, source, expected, miss);
    }
    if let Some(GuardRealmFields { expected }) = admitted::<KIND, GuardRealm_, _, _>(operation) {
        return super::guard::realm(stage, frame, expected, miss);
    }
    if let Some(GuardDeclaredFields { source, mask }) =
        admitted::<KIND, GuardDeclared_, _, _>(operation)
    {
        return super::guard::declared(stage, source, mask, miss);
    }
    if let Some(GuardPrototypeFields {
        source,
        shape,
        link,
    }) = admitted::<KIND, GuardPrototype_, _, _>(operation)
    {
        return super::guard::prototype(stage, source, (shape, link), miss).map(drop);
    }
    if let Some(GuardShapeFields {
        source,
        shape,
        form,
    }) = admitted::<KIND, GuardShape_, _, _>(operation)
    {
        return super::guard::shape(stage, source, (shape, form), miss).map(drop);
    }
    if let Some(GuardStoresFields { specialized }) = admitted::<KIND, GuardStores_, _, _>(operation)
    {
        return super::guard::stores(stage, specialized, miss);
    }
    let BackEdgeFields { proof } = admitted::<KIND, BackEdge_, _, _>(operation)?;
    super::guard::back_edge(stage, frame, proof)
}
