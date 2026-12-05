//! A node's end: cancel what it left unfinished, fail through failed subtests, release what
//! it held and report it to its parent (Node's `postRun`).
use super::summary::{report, summarize};
use super::*;

/// What a finished node hands back to its owners once it is retired.
struct Retired {
    parent: Option<NodeId>,
    completion: Option<RootId>,
    mock: Option<RootId>,
    held: Vec<RootId>,
}

/// Node's `postRun`: cancel unfinished children, fail through failed subtests, report.
pub(super) fn finish(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let children = with_state(c, |state| state.tree[id].children.clone());
    for child in &children {
        cancel(c, *child, CANCELLED_BY_PARENT)?;
    }
    fail_through_subtests(c, id, &children)?;
    let retired = retire(c, id);
    let parent = retired.parent;
    release_retired(c, retired)?;
    match parent {
        Some(parent) => notify_parent(c, id, parent),
        None => summarize(c),
    }
}

/// Node's `#cancel` then `postRun` for an unfinished node.
pub(super) fn cancel(c: &mut Context<'_>, id: NodeId, message: &str) -> Result<(), RootedError> {
    let (finished, started) = with_state(c, |state| {
        (
            state.tree[id].step.is_finished(),
            state.tree[id].started.is_some(),
        )
    });
    if finished {
        return Ok(());
    }
    let failed = with_state(c, |state| state.tree[id].failure.is_some());
    if !failed {
        fail(
            c,
            id,
            FailureType::CancelledByParent,
            Cause::Message(message.to_owned()),
        )?;
    }
    if !started {
        with_state(c, |state| start(state, id));
    }
    finish(c, id)
}

/// A node whose own run passed but whose subtests failed fails with their count.
fn fail_through_subtests(
    c: &mut Context<'_>,
    id: NodeId,
    children: &[NodeId],
) -> Result<(), RootedError> {
    let failed = with_state(c, |state| {
        children
            .iter()
            .filter(|child| {
                let child = &state.tree[**child];
                child.failure.is_some() && !child.todo()
            })
            .count()
    });
    let passed = with_state(c, |state| state.tree[id].failure.is_none());
    if failed > 0 && passed {
        let plural = if failed > 1 { "s" } else { "" };
        fail(
            c,
            id,
            FailureType::SubtestsFailed,
            Cause::Message(format!("{failed} subtest{plural} failed")),
        )?;
    }
    Ok(())
}

/// Mark the node finished and take what it held, leaving nothing reachable from it.
fn retire(c: &mut Context<'_>, id: NodeId) -> Retired {
    with_state(c, |state| {
        let node = &mut state.tree[id];
        let cancelled = node.failure.as_ref().is_some_and(failure::is_cancellation);
        node.step = Step::Finished { cancelled };
        node.duration_ms = node.started.map_or(0.0, |started| {
            started.elapsed().as_secs_f64() * MILLISECONDS_PER_SECOND
        });
        let hooks = std::mem::take(&mut node.hooks);
        let held = [
            node.body.take(),
            node.context.take(),
            node.signal.take(),
            node.assert.take(),
            node.build.take(),
            node.before_pending.take(),
        ]
        .into_iter()
        .flatten()
        .chain(
            [
                hooks.before,
                hooks.after,
                hooks.before_each,
                hooks.after_each,
            ]
            .into_iter()
            .flatten(),
        )
        .collect();
        Retired {
            parent: node.parent,
            completion: node.completion.take(),
            mock: node.mock.take(),
            held,
        }
    })
}

/// Release what a retired node held: reset its mock, drop its roots, settle its completion.
fn release_retired(c: &mut Context<'_>, retired: Retired) -> Result<(), RootedError> {
    if let Some(mock) = retired.mock {
        let reset = get(c, mock, "reset")?;
        c.call_rooted(reset, mock, &[])?;
        c.release_root(mock);
    }
    for root in retired.held {
        c.release_root(root);
    }
    if let Some(completion) = retired.completion {
        let undefined = c.undefined();
        c.resolve_promise_rooted(completion, undefined)?;
        c.release_root(completion);
    }
    Ok(())
}

/// A finished child reports itself when it belongs to the root, frees its parent's running
/// slot and lets the parent continue.
fn notify_parent(c: &mut Context<'_>, id: NodeId, parent: NodeId) -> Result<(), RootedError> {
    if parent == ROOT && !with_state(c, |state| state.tree[id].filtered) {
        report(c, id)?;
    }
    with_state(c, |state| {
        let parent = &mut state.tree[parent];
        if parent.running_child == Some(id) {
            parent.running_child = None;
        }
    });
    schedule(c, parent)
}
