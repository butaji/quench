//! Advancing a node's steps until it suspends or finishes: start, awaiting, hooks, body
//! and children.
use super::hook_steps::{hooks, index};
use super::settle::complete;
use super::teardown::finish;
use super::timeouts::start_timeout;
use super::*;

/// Whether `drive` keeps stepping the node or returns to its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Continue,
    Suspend,
}

/// Advance node `id` until it suspends or finishes.
pub(super) fn drive(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    loop {
        let (kind, step) = with_state(c, |state| {
            let node = &state.tree[id];
            (node.kind, node.step)
        });
        if step.is_finished() {
            return Ok(());
        }
        if advance(c, id, kind, step)? == Flow::Suspend {
            return Ok(());
        }
    }
}

/// The work of the node's current step.
fn advance(c: &mut Context<'_>, id: NodeId, kind: Kind, step: Step) -> Result<Flow, RootedError> {
    match step {
        Step::Pending => start_node(c, id, kind, step),
        Step::Build | Step::AwaitBefore => await_pending(c, id, step),
        Step::Body => run_body(c, id),
        Step::Children => run_children(c, id, kind),
        Step::Finishing => finish(c, id).map(|()| Flow::Suspend),
        Step::Finished { .. } => Ok(Flow::Suspend),
        Step::ParentBefore(..)
        | Step::OwnBefore(..)
        | Step::BeforeEach(..)
        | Step::AfterEach(..)
        | Step::After(..) => run_hook(c, id, kind, step),
    }
}

/// `Pending`: the node takes its test number, or is filtered out and finishes at once.
fn start_node(
    c: &mut Context<'_>,
    id: NodeId,
    kind: Kind,
    step: Step,
) -> Result<Flow, RootedError> {
    if with_state(c, |state| start(state, id)) {
        finish(c, id)?;
        return Ok(Flow::Suspend);
    }
    with_state(c, |state| state.tree[id].started = Some(Instant::now()));
    with_state(c, |state| state.tree[id].step = next(kind, step));
    Ok(Flow::Continue)
}

/// `Build` and `AwaitBefore`: wait for a suite's pending body or the parent's `before`
/// hooks, if any.
fn await_pending(c: &mut Context<'_>, id: NodeId, step: Step) -> Result<Flow, RootedError> {
    let pending = with_state(c, |state| match step {
        Step::Build => state.tree[id].build.take(),
        Step::Pending
        | Step::AwaitBefore
        | Step::ParentBefore(..)
        | Step::OwnBefore(..)
        | Step::BeforeEach(..)
        | Step::Body
        | Step::Children
        | Step::AfterEach(..)
        | Step::After(..)
        | Step::Finishing
        | Step::Finished { .. } => state.tree[id]
            .parent
            .and_then(|parent| state.tree[parent].before_pending),
    });
    match pending {
        Some(pending) => {
            let completion = wait(c, id, pending)?;
            proceed(c, id, completion)?;
            Ok(Flow::Suspend)
        }
        None => {
            complete(c, id, Ok(()))?;
            Ok(Flow::Continue)
        }
    }
}

/// `Body`: start the test's timeout, then call the body, with `done` when it takes one.
fn run_body(c: &mut Context<'_>, id: NodeId) -> Result<Flow, RootedError> {
    let Some(body) = with_state(c, |state| state.tree[id].body) else {
        complete(c, id, Ok(()))?;
        return Ok(Flow::Continue);
    };
    start_timeout(c, id)?;
    let receiver = context(c, id)?;
    if !takes_done_callback(c, body)? {
        let completion = invoke(c, id, body, receiver, &[receiver])?;
        proceed(c, id, completion)?;
        return Ok(Flow::Suspend);
    }
    call_with_done(c, id, body, receiver)
}

/// Node's `fn.length >= 2`: a body declaring `(context, done)` is callback style.
fn takes_done_callback(c: &mut Context<'_>, body: RootId) -> Result<bool, RootedError> {
    let length = get(c, body, "length")?;
    Ok(c.rooted_value(length)
        .and_then(|value| value.as_number())
        .is_some_and(|length| length >= DONE_CALLBACK_ARITY))
}

/// A callback-style body runs with `done`; one that also returns a thenable fails.
fn call_with_done(
    c: &mut Context<'_>,
    id: NodeId,
    body: RootId,
    receiver: RootId,
) -> Result<Flow, RootedError> {
    let data = reaction_data(c, id)?;
    let done = function(
        c,
        crate::host::shared_vm::operation!("nodeTestDone"),
        "done",
        data,
    )?;
    match invoke(c, id, body, receiver, &[receiver, done])? {
        Completion::Settled(Ok(())) => {}
        Completion::Settled(Err(error)) => proceed(c, id, Completion::Settled(Err(error)))?,
        Completion::Suspended => fail(
            c,
            id,
            FailureType::CallbackAndPromisePresent,
            Cause::Message(CALLBACK_AND_PROMISE.to_owned()),
        )?,
    }
    Ok(Flow::Suspend)
}

/// `Children`: run the next child, or finish once every child has run.
fn run_children(c: &mut Context<'_>, id: NodeId, kind: Kind) -> Result<Flow, RootedError> {
    let (next_child, running, blocked) = with_state(c, |state| {
        let node = &state.tree[id];
        (
            node.children.get(node.started_children).copied(),
            node.running_child,
            node.skipped() || node.failure.is_some(),
        )
    });
    if running.is_some() {
        return Ok(Flow::Suspend);
    }
    match next_child {
        Some(child) if !blocked => {
            with_state(c, |state| state.tree[id].running_child = Some(child));
            drive(c, child)?;
            Ok(Flow::Suspend)
        }
        None if kind == Kind::Root && !with_state(c, |state| state.draining) => Ok(Flow::Suspend),
        _ => {
            with_state(c, |state| state.tree[id].step = next(kind, Step::Children));
            Ok(Flow::Continue)
        }
    }
}

/// A hook step: run the next hook of its list, or move on once the list is spent.
fn run_hook(c: &mut Context<'_>, id: NodeId, kind: Kind, step: Step) -> Result<Flow, RootedError> {
    let (list, owner) = with_state(c, |state| hooks(state, id, step));
    let position = index(step).unwrap_or_default();
    if position == 0 {
        mark_before_ran(c, id, owner, step);
    }
    let Some(hook) = list.get(position).copied() else {
        with_state(c, |state| state.tree[id].step = next(kind, step));
        return Ok(Flow::Continue);
    };
    let receiver = context(c, hook_receiver(id, owner, step))?;
    let completion = invoke(c, id, hook, receiver, &[receiver])?;
    proceed(c, id, completion)?;
    Ok(Flow::Suspend)
}

/// The first hook of a `before` step marks the hooks it runs as run.
fn mark_before_ran(c: &mut Context<'_>, id: NodeId, owner: NodeId, step: Step) {
    with_state(c, |state| match step {
        Step::ParentBefore(_) if owner != id => state.tree[owner].ran_before = true,
        Step::OwnBefore(_) => state.tree[id].ran_before = true,
        Step::Pending
        | Step::Build
        | Step::AwaitBefore
        | Step::ParentBefore(..)
        | Step::BeforeEach(..)
        | Step::Body
        | Step::Children
        | Step::AfterEach(..)
        | Step::After(..)
        | Step::Finishing
        | Step::Finished { .. } => {}
    });
}

/// The node a hook receives as its context: its own for each-hooks, else its owner's.
fn hook_receiver(id: NodeId, owner: NodeId, step: Step) -> NodeId {
    if matches!(step, Step::BeforeEach(_) | Step::AfterEach(_)) {
        id
    } else {
        owner
    }
}
