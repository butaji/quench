//! The test lifecycle as a state machine: each node steps through Node's `Test.run` /
//! `Suite.run` (parent `before`, `beforeEach`, body, `afterEach`, `after`, or a suite's
//! children), suspending on a returned thenable and resuming in its reaction.
use super::failure::{self, Cause, FailureType, Inspection};
use super::{HookKind, Kind, NodeId, Output, ROOT, State, context, function, with_state};
use crate::modules::js::{Context, define, get};
use quench_runtime::units::MILLISECONDS_PER_SECOND;
use quench_runtime::{RootId, RootedError};
use std::time::Instant;

#[path = "run/driver.rs"]
mod driver;
#[path = "run/hook_steps.rs"]
mod hook_steps;
#[path = "run/settle.rs"]
mod settle;
#[path = "run/summary.rs"]
mod summary;
#[path = "run/teardown.rs"]
mod teardown;
#[path = "run/test_events.rs"]
mod test_events;
#[path = "run/timeouts.rs"]
mod timeouts;
#[path = "run/uncaught.rs"]
mod uncaught;

use driver::drive;
use settle::complete;
pub(super) use test_events::{events, summary_event};
pub(crate) use timeouts::timed_out;
pub(crate) use uncaught::{before_exit, process_error};

/// A body declaring `(context, done)` is callback style (Node: `fn.length >= 2`).
const DONE_CALLBACK_ARITY: f64 = 2.0;
const CANCELLED_BY_PARENT: &str = "test did not finish before its parent and was cancelled";
const CANCELLED_AT_EXIT: &str =
    "Promise resolution is still pending but the event loop has already resolved";
const CALLBACK_AND_PROMISE: &str = "passed a callback but also returned a Promise";
/// Node's `kGenericUserError`.
const FAILURE_EXIT_CODE: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Pending,
    /// A suite awaiting its body's promise (Node's `buildSuite`).
    Build,
    /// Awaiting the parent's `before` hooks that ran as they were added.
    AwaitBefore,
    ParentBefore(usize),
    OwnBefore(usize),
    BeforeEach(usize),
    Body,
    Children,
    AfterEach(usize),
    After(usize),
    Finishing,
    Finished {
        cancelled: bool,
    },
}

impl Step {
    pub(super) fn is_finished(self) -> bool {
        matches!(self, Self::Finished { .. })
    }

    pub(super) fn is_cancelled(self) -> bool {
        matches!(self, Self::Finished { cancelled: true })
    }
}

/// The step after `step` for a node of `kind`: the order of Node's `run()`.
fn next(kind: Kind, step: Step) -> Step {
    match step {
        Step::Pending => first_step(kind),
        Step::Build => only_for(kind == Kind::Suite, Step::AwaitBefore),
        Step::AwaitBefore => Step::ParentBefore(0),
        Step::ParentBefore(_) => after_parent_before(kind),
        Step::BeforeEach(_) => only_for(kind == Kind::Test, Step::Body),
        Step::Body => only_for(kind == Kind::Test, Step::AfterEach(0)),
        Step::AfterEach(_) => only_for(kind == Kind::Test, Step::After(0)),
        Step::OwnBefore(_) => Step::Children,
        Step::Children => Step::After(0),
        Step::After(..)
        | Step::Finishing
        | Step::Finished { .. } => Step::Finishing,
    }
}

fn first_step(kind: Kind) -> Step {
    match kind {
        Kind::Test => Step::AwaitBefore,
        Kind::Suite => Step::Build,
        Kind::Root => Step::OwnBefore(0),
    }
}

fn after_parent_before(kind: Kind) -> Step {
    match kind {
        Kind::Test => Step::BeforeEach(0),
        Kind::Suite => Step::OwnBefore(0),
        Kind::Root => Step::Finishing,
    }
}

fn only_for(condition: bool, step: Step) -> Step {
    if condition { step } else { Step::Finishing }
}

/// Where a node goes when a step before its body fails: straight to its cleanup hooks.
fn cleanup(kind: Kind) -> Step {
    if kind == Kind::Test {
        Step::AfterEach(0)
    } else {
        Step::After(0)
    }
}

/// A call's completion: settled now, or a thenable whose reaction resumes the node.
enum Completion {
    Settled(Result<(), RootId>),
    Suspended,
}

/// Run `callee` for node `id`; a thenable result suspends the node until it settles.
fn invoke(
    c: &mut Context<'_>,
    id: NodeId,
    callee: RootId,
    this: RootId,
    args: &[RootId],
) -> Result<Completion, RootedError> {
    with_state(c, |state| state.building.push(id));
    let result = c.call_rooted(callee, this, args);
    with_state(c, |state| state.building.pop());
    match result {
        Ok(value) => wait(c, id, value),
        Err(RootedError {
            exception: Some(error),
            ..
        }) => Ok(Completion::Settled(Err(error))),
        Err(error) => Err(error),
    }
}

fn thenable(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(None);
    }
    let then = get(c, value, "then")?;
    Ok(c.is_callable_rooted(then)?.then_some(then))
}

fn wait(c: &mut Context<'_>, id: NodeId, value: RootId) -> Result<Completion, RootedError> {
    let Some(then) = thenable(c, value)? else {
        return Ok(Completion::Settled(Ok(())));
    };
    let data = reaction_data(c, id)?;
    let fulfilled = function(
        c,
        crate::host::shared_vm::operation!("nodeTestSettledFulfilled"),
        "",
        data,
    )?;
    let rejected = function(
        c,
        crate::host::shared_vm::operation!("nodeTestSettledRejected"),
        "",
        data,
    )?;
    match c.call_rooted(then, value, &[fulfilled, rejected]) {
        Ok(_) => Ok(Completion::Suspended),
        Err(RootedError {
            exception: Some(error),
            ..
        }) => Ok(Completion::Settled(Err(error))),
        Err(error) => Err(error),
    }
}

/// `[node, awaiting]`: which node a reaction resumes and which settlement it reports.
fn reaction_data(c: &mut Context<'_>, id: NodeId) -> Result<RootId, RootedError> {
    let token = with_state(c, |state| {
        let node = &mut state.tree[id];
        node.awaiting += 1;
        node.awaiting
    });
    let node = c.number(id as f64);
    let token = c.number(f64::from(token));
    c.array_rooted(&[node, token])
}

/// The node a reaction resumes, unless it finished or awaits a newer settlement.
fn reaction_target(c: &mut Context<'_>) -> Result<Option<NodeId>, RootedError> {
    let data = c.host_function_data()?;
    let node = get(c, data, "0")?;
    let token = get(c, data, "1")?;
    let id = c
        .rooted_value(node)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as NodeId;
    let token = c
        .rooted_value(token)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as u32;
    Ok(with_state(c, |state| {
        let node = &mut state.tree[id];
        let current = !node.step.is_finished() && node.awaiting == token;
        if current {
            node.awaiting += 1;
        }
        current.then_some(id)
    }))
}

pub(crate) fn settled_fulfilled(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(id) = reaction_target(c)? {
        complete(c, id, Ok(()))?;
        drive(c, id)?;
    }
    Ok(c.undefined())
}

pub(crate) fn settled_rejected(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(id) = reaction_target(c)? {
        let reason = args.first().copied().unwrap_or_else(|| c.undefined());
        let reason = c.retain(reason)?;
        complete(c, id, Err(reason))?;
        drive(c, id)?;
    }
    Ok(c.undefined())
}

/// A callback-style test's `done(error)`.
pub(crate) fn done_callback(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(id) = reaction_target(c)? {
        let error = args
            .first()
            .copied()
            .filter(|error| c.truthy_rooted(*error).unwrap_or(false));
        let result = match error {
            Some(error) => Err(c.retain(error)?),
            None => Ok(()),
        };
        complete(c, id, result)?;
        drive(c, id)?;
    }
    Ok(c.undefined())
}

fn inspection(state: &State) -> Inspection {
    Inspection {
        colored: match &state.output {
            Some(Output::Render(reporter)) => {
                reporter.style() == super::report::Style::Spec { colors: true }
            }
            Some(Output::Stream) => true,
            None => false,
        },
    }
}

/// Record a failure unless the node already failed (Node's `fail`).
fn fail(
    c: &mut Context<'_>,
    id: NodeId,
    kind: FailureType,
    cause: Cause,
) -> Result<(), RootedError> {
    let (failed, inspection) = with_state(c, |state| {
        (state.tree[id].failure.is_some(), inspection(state))
    });
    if failed {
        return Ok(());
    }
    let failure = failure::capture(c, kind, cause, inspection)?;
    with_state(c, |state| state.tree[id].failure = Some(failure));
    Ok(())
}

/// Node awaits every hook and body, so even a synchronous one resumes its test in a
/// later microtask: a subtest the body did not await is still running when it returns.
fn proceed(c: &mut Context<'_>, id: NodeId, completion: Completion) -> Result<(), RootedError> {
    let Completion::Settled(result) = completion else {
        return Ok(());
    };
    let promise = c.pending_promise_rooted()?;
    match result {
        Ok(()) => {
            let undefined = c.undefined();
            c.resolve_promise_rooted(promise, undefined)?;
        }
        Err(error) => c.reject_promise_rooted(promise, error)?,
    }
    match wait(c, id, promise)? {
        Completion::Settled(result) => {
            complete(c, id, result)?;
            drive(c, id)
        }
        Completion::Suspended => Ok(()),
    }
}

/// A `before` hook added to a node that already started runs at once (Node's
/// `createHook`); its children await it before their own hooks.
pub(super) fn run_before_now(
    c: &mut Context<'_>,
    owner: NodeId,
    hook: RootId,
) -> Result<(), RootedError> {
    let receiver = context(c, owner)?;
    let promise =
        crate::modules::webstreams_shared_vm::promise_call(c, hook, receiver, &[receiver])?;
    let promise = match with_state(c, |state| state.tree[owner].before_pending) {
        Some(previous) => {
            let then = get(c, previous, "then")?;
            let undefined = c.undefined();
            let chained = c.call_rooted(then, previous, &[undefined, undefined])?;
            let then = get(c, chained, "then")?;
            let after = function(
                c,
                crate::host::shared_vm::operation!("nodeTestChainBefore"),
                "",
                promise,
            )?;
            c.call_rooted(then, chained, &[after])?
        }
        None => promise,
    };
    c.mark_promise_handled_rooted(promise)?;
    let promise = c.retain(promise)?;
    with_state(c, |state| state.tree[owner].before_pending = Some(promise));
    Ok(())
}

pub(crate) fn chain_before(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    c.host_function_data()
}

/// A suite's body runs as it is registered; a returned promise delays its children.
pub(super) fn build_suite(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let Some(body) = with_state(c, |state| state.tree[id].body) else {
        return Ok(());
    };
    let receiver = context(c, id)?;
    with_state(c, |state| state.building.push(id));
    let result = c.call_rooted(body, receiver, &[receiver]);
    with_state(c, |state| state.building.pop());
    match result {
        Ok(value) => {
            if thenable(c, value)?.is_some() {
                let value = c.retain(value)?;
                with_state(c, |state| state.tree[id].build = Some(value));
            }
            Ok(())
        }
        Err(RootedError {
            exception: Some(error),
            ..
        }) => fail(c, id, FailureType::TestCode, Cause::Thrown(error)),
        Err(error) => Err(error),
    }
}

/// Resume `id` in a microtask, after the code registering tests has finished.
pub(super) fn schedule(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let data = c.number(id as f64);
    let resume = function(
        c,
        crate::host::shared_vm::operation!("nodeTestResume"),
        "",
        data,
    )?;
    c.queue_microtask_rooted(resume, &[])
}

pub(crate) fn resume(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let id = c
        .rooted_value(data)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as NodeId;
    pump(c, id)?;
    Ok(c.undefined())
}

/// Start the next child of `id` if none is running: a test's subtests run as `t.test`
/// registers them, a suite's and the root's at their children step.
pub(super) fn pump(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let (kind, step, running, next_child) = with_state(c, |state| {
        let node = &state.tree[id];
        (
            node.kind,
            node.step,
            node.running_child,
            node.children.get(node.started_children).copied(),
        )
    });
    if step.is_finished() || running.is_some() {
        return Ok(());
    }
    match kind {
        Kind::Test => {
            if let Some(child) = next_child {
                with_state(c, |state| state.tree[id].running_child = Some(child));
                drive(c, child)?;
            }
            Ok(())
        }
        Kind::Root if step == Step::Pending => drive(c, id),
        _ if step == Step::Children => drive(c, id),
        Kind::Root
        | Kind::Suite => Ok(()),
    }
}

/// Node's `start`: apply the `--test-only` filter, or take the next test number; returns
/// whether the node is filtered out. A node cancelled before it started lasts no time.
fn start(state: &mut State, id: NodeId) -> bool {
    let only_filter = state.only_filter;
    let node = &state.tree[id];
    let Some(parent) = node.parent else {
        return false;
    };
    let filtered = only_filter
        && node.failure.is_none()
        && !node.only
        && !node.has_only
        && (state.tree[parent].run_only || state.tree[parent].has_only);
    state.tree[parent].started_children += 1;
    if !filtered {
        state.tree[parent].numbered_children += 1;
        state.tree[id].number = state.tree[parent].numbered_children;
    }
    state.tree[id].filtered = filtered;
    filtered
}
