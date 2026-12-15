//! Applying a settled step's result: the failure it records and the step that follows it.
use super::hook_steps::{index, with_index};
use super::timeouts::clear_timeout;
use super::*;

/// Apply a settled step's result and move to the step after it.
pub(super) fn complete(
    c: &mut Context<'_>,
    id: NodeId,
    result: Result<(), RootId>,
) -> Result<(), RootedError> {
    let (kind, step) = with_state(c, |state| (state.tree[id].kind, state.tree[id].step));
    if step == Step::Body {
        clear_timeout(c, id)?;
    }
    let next_step = match result {
        Ok(()) => fulfilled_step(c, id, kind, step)?,
        Err(error) => rejected_step(c, id, kind, step, error)?,
    };
    with_state(c, |state| state.tree[id].step = next_step);
    Ok(())
}

/// A step that settled fulfilled: a body checks its plan, then the step advances.
fn fulfilled_step(
    c: &mut Context<'_>,
    id: NodeId,
    kind: Kind,
    step: Step,
) -> Result<Step, RootedError> {
    if step == Step::Body {
        check_plan(c, id)?;
    }
    Ok(match index(step) {
        Some(index) => with_index(step, index + 1),
        None => next(kind, step),
    })
}

/// A step that settled rejected records its failure, then moves on: a hook before the body
/// cleans up at once. A step with no failure to record just moves on.
fn rejected_step(
    c: &mut Context<'_>,
    id: NodeId,
    kind: Kind,
    step: Step,
    error: RootId,
) -> Result<Step, RootedError> {
    let (failure, after) = match step {
        Step::Build | Step::Body => (Some(FailureType::TestCode), next(kind, step)),
        Step::AwaitBefore | Step::ParentBefore(_) | Step::OwnBefore(_) | Step::BeforeEach(_) => {
            (Some(FailureType::Hook), cleanup(kind))
        }
        Step::AfterEach(_) | Step::After(_) => (Some(FailureType::Hook), next(kind, step)),
        Step::Pending
        | Step::Children
        | Step::Finishing
        | Step::Finished { .. } => (None, next(kind, step)),
    };
    if let Some(failure) = failure {
        fail(c, id, failure, Cause::Thrown(error))?;
    }
    Ok(after)
}

/// A body that settled with a `t.plan(n)` must have made exactly `n` assertions.
fn check_plan(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let unmet = with_state(c, |state| {
        let node = &state.tree[id];
        node.plan
            .filter(|expected| *expected != node.assertions)
            .map(|expected| (expected, node.assertions))
    });
    if let Some((expected, actual)) = unmet {
        let message = format!("plan expected {expected} assertions but received {actual}");
        fail(c, id, FailureType::TestCode, Cause::Message(message))?;
    }
    Ok(())
}
