//! Capture access as staged rows: a read of the capture `slot`, `depth` scopes out, and a store
//! to it. The frame owns where captures live (the running function's dense slots, the
//! environment chain the VM walks); the row owns the order of effects, so a store reads its
//! source once and a read defines its destination once. A binding the frame's own access does
//! not take (an uninitialized `let`, a `const`, a shared slot) is the interpreter's exact path.

use super::op_kind::{KindGroup, admitted, route, kind_group, kind_types::*};
use super::{ArenaStage, NumericFrame, NumericStage, Operation, Step};

/// Whether the decoded `operation` reads or writes a capture (`LoadCapture`, `StoreCapture`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn is_capture_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::LoadCapture { .. } | Operation::StoreCapture { .. }))
}

kind_group!(CaptureKinds_ = LoadCapture_, StoreCapture_);

/// A capture read or write. Only an admitted operation can access the frame.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, LoadCapture_, LoadCaptureFields { destination, depth, slot, root } => {
        stage.heap_read();
        let Some((value, fact)) = frame.capture_slot(stage, depth, slot, root) else {
            return Step::Unresolved;
        };
        frame.write(stage, destination, value, fact);
        Step::Value(value)
    });
    let Some(StoreCaptureFields { source, depth, slot }) =
        admitted::<KIND, StoreCapture_, _, _>(operation)
    else {
        return Step::Unresolved;
    };
    let value = frame.tagged(stage, source);
    stage.heap_write();
    let fact = frame.tagged_fact(source);
    match frame.store_capture(stage, depth, slot, value, fact) {
        Some(()) => Step::Value(value),
        None => Step::Unresolved,
    }
}

#[cfg(test)]
#[path = "captures/tests.rs"]
mod tests;
