//! The tier guards and the taken back edge of `step`: each proves a fact where it holds, and leaves
//! the row at its miss edge where it does not.
use super::dispatch::GUARD_KINDS;
use super::*;

/// `BackEdge` under `proof`: polls the interrupt flag, then counts the taken edge, run as its step. The
/// b-jit's jump stencils and the interpreter's loop edges (`dispatch_fast::loop_edge_step`) run it.
#[inline(always)]
pub fn step_back_edge_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    super::dispatch::step_of::<KIND, _, _>(stage, frame, Operation::BackEdge { proof })
}

/// A tier guard, or a taken back edge's poll and count (`step`): `Step::Value` where the proof holds,
/// `Step::Unresolved` where the row leaves.
#[inline(always)]
pub(super) fn guard_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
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

/// The identity and liveness guards, then the rest of `guard_step_of`'s guards.
#[inline(always)]
fn guard_held_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardIdentity { source, expected } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_IDENTITY]) } {
                super::guard::identity(stage, source, expected, miss)
            } else {
                unreachable!()
            }
        }
        Operation::GuardLive => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_LIVE]) } {
                super::guard::live(stage, frame, miss)
            } else {
                unreachable!()
            }
        }
        rest => guard_realm_held_of::<KIND, S, F>(stage, frame, rest, miss),
    }
}

/// The realm and declaration guards of `guard_step_of`.
#[inline(always)]
fn guard_realm_held_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardRealm { expected } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_REALM]) } {
                super::guard::realm(stage, frame, expected, miss)
            } else {
                unreachable!()
            }
        }
        Operation::GuardDeclared { source, mask } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_DECLARED]) } {
                super::guard::declared(stage, source, mask, miss)
            } else {
                unreachable!()
            }
        }
        rest => guard_shape_held_of::<KIND, S, F>(stage, frame, rest, miss),
    }
}

/// The prototype and shape guards of `guard_step_of`.
#[inline(always)]
fn guard_shape_held_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardPrototype {
            source,
            records,
            shape,
            link,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_PROTOTYPE]) } {
                super::guard::prototype(stage, records, source, (shape, link), miss).map(drop)
            } else {
                unreachable!()
            }
        }
        Operation::GuardShape {
            source,
            records,
            shape,
            form,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_SHAPE]) } {
                super::guard::shape(stage, records, source, (shape, form), miss).map(drop)
            } else {
                unreachable!()
            }
        }
        rest => guard_stores_held_of::<KIND, S, F>(stage, frame, rest, miss),
    }
}

/// The store-set guard and the back edge of `guard_step_of`; any other operation is unresolved.
#[inline(always)]
fn guard_stores_held_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardStores { specialized } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::GUARD_STORES]) } {
                super::guard::stores(stage, specialized, miss)
            } else {
                unreachable!()
            }
        }
        Operation::BackEdge { proof } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::BACK_EDGE]) } {
                super::guard::back_edge(stage, frame, proof)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { super::op_kind::outside(KIND, GUARD_KINDS) } {
                unreachable!("`guard_step` sends only guards and back edges")
            } else {
                unreachable!()
            }
        }
    }
}

/// `guard_step_of` for any operation.
#[inline(always)]
fn guard_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    guard_step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}
