//! Promise job contexts: capture, entry and release of the store frames they run in.

use super::*;

/// The async id of no resource, which a Promise job without one runs under.
pub(super) const NO_ASYNC_ID: u64 = 0;
/// A Promise job captured with no resource while no promise hook observed it.
pub(super) const UNOBSERVED_JOB: JobContext = JobContext {
    resource: None,
    execution: NO_ASYNC_ID,
    trigger: NO_ASYNC_ID as i64,
};

/// Snapshot the currently visible stores under a fresh identity for one Promise job, so a
/// later `enterWith` cannot mutate the context of the job that registered it.
#[inline]
pub(crate) fn capture_job_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    resource: Option<quench_runtime::HostExecutionContext>,
) -> Option<u64> {
    let mut shared = shared_state.borrow_mut();
    let state = &mut shared.async_hooks;
    // A job with no resource, no Promise hook and no visible store has nothing to snapshot:
    // it runs in a fresh, empty frame (`enter_unobserved_job`), as V8 runs a microtask whose
    // continuation-preserved embedder data is undefined.
    if resource.is_none() && !state.tracks_promises() && !state.has_visible_store() {
        return None;
    }
    Some(snapshot_job_context(state, resource))
}

#[cold]
pub(super) fn snapshot_job_context(
    state: &mut crate::modules::async_hooks_state::SharedAsyncHooksState,
    resource: Option<quench_runtime::HostExecutionContext>,
) -> u64 {
    let token = state.next_job_id;
    state.next_job_id = token
        .checked_add(1)
        .expect("private Promise job token space exhausted");
    // Without a Promise hook a job has no async resource, and Node runs it with execution
    // and trigger ids 0 (`executionAsyncId()` in a `then` callback).
    // Only a job that differs from `UNOBSERVED_JOB` is recorded.
    let (execution, trigger) = match resource {
        Some(id) => (
            id.0,
            *state
                .context_triggers
                .get(&id.0)
                .expect("Promise resource trigger registered"),
        ),
        None if !state.tracks_promises() => (UNOBSERVED_JOB.execution, UNOBSERVED_JOB.trigger),
        None => (
            state.identity.current_async_id(),
            state.identity.current_trigger_id(),
        ),
    };
    let job = JobContext {
        resource: resource.map(|id| id.0),
        execution,
        trigger,
    };
    if job != UNOBSERVED_JOB {
        state.job_resources.insert(token, job);
    }
    let source = state.identity.store_context();
    inherit_stores(state, source, StoreContext::Job(token));
    token
}

/// A Promise created while no promise hook was installed has no async resource. Like
/// Node's promise before/after hooks, a job running once a hook is installed gives its
/// Promise one on demand, without an init event or destroy tracking.
pub(super) fn tracked_job(
    state: &mut crate::modules::async_hooks_state::SharedAsyncHooksState,
    token: u64,
) -> JobContext {
    // Only jobs captured under a Promise hook are recorded: without one, every job is unobserved.
    let job = if state.job_resources.is_empty() {
        UNOBSERVED_JOB
    } else {
        state
            .job_resources
            .get(&token)
            .copied()
            .unwrap_or(UNOBSERVED_JOB)
    };
    if job.resource.is_some() || !state.tracks_promises() {
        return job;
    }
    let trigger = state.default_trigger_async_id() as i64;
    let id = state.identity.allocate_async_id();
    let job = JobContext {
        resource: Some(id),
        execution: id,
        trigger,
    };
    state.job_resources.insert(token, job);
    job
}

/// Public identity and private ALS ownership are separate projections.
pub(crate) fn enter_job_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    token: u64,
) -> u64 {
    let mut shared = shared_state.borrow_mut();
    let state = &mut shared.async_hooks;
    let job = tracked_job(state, token);
    let previous = (
        state.identity.current_async_id(),
        state.identity.current_trigger_id(),
        state.identity.store_context(),
    );
    state.job_stack.push(previous);
    state.identity.replace_current_async_id(job.execution);
    state.identity.replace_current_trigger_id(job.trigger);
    state
        .identity
        .replace_store_context(StoreContext::Job(token));
    previous.0
}

/// Enters the job of `capture_job_context`'s `None`, unless the job queue has `entered` it for
/// an earlier job: execution and trigger ids 0, as Node runs a Promise job without a
/// resource, and an empty store frame (`end_unobserved_job` empties it after each job). A
/// Promise hook installed since the capture gives the job a storeless token, which runs as a
/// captured one.
#[inline]
pub(crate) fn enter_unobserved_job(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    entered: bool,
) -> Option<u64> {
    let mut shared = shared_state.borrow_mut();
    let state = &mut shared.async_hooks;
    if state.tracks_promises() {
        let token = state.next_job_id;
        state.next_job_id = token
            .checked_add(1)
            .expect("private Promise job token space exhausted");
        return Some(token);
    }
    if !entered {
        enter_unobserved_frame(state);
    }
    None
}

#[cold]
pub(super) fn enter_unobserved_frame(
    state: &mut crate::modules::async_hooks_state::SharedAsyncHooksState,
) {
    let previous = (
        state.identity.current_async_id(),
        state.identity.current_trigger_id(),
        state.identity.store_context(),
    );
    state.job_stack.push(previous);
    state
        .identity
        .replace_current_async_id(UNOBSERVED_JOB.execution);
    state
        .identity
        .replace_current_trigger_id(UNOBSERVED_JOB.trigger);
    state
        .identity
        .replace_store_context(unobserved_frame(previous.2));
}

/// The frame of an unobserved job that runs inside `outer`'s.
pub(super) fn unobserved_frame(outer: StoreContext) -> StoreContext {
    match outer {
        StoreContext::Unobserved(depth) => StoreContext::Unobserved(depth + 1),
        StoreContext::Resource(..)
        | StoreContext::Job(..) => StoreContext::Unobserved(0),
    }
}

/// Releases what an unobserved job's `enterWith` left in the frame the queue's next unobserved
/// jobs run in.
#[inline]
pub(crate) fn end_unobserved_job(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Vec<RootId> {
    if shared_state.borrow().async_hooks.local_stores.is_empty() {
        return Vec::new();
    }
    let frame = shared_state.borrow().async_hooks.identity.store_context();
    take_store_context(shared_state, frame)
}

/// Leaves `enter_unobserved_job`'s context: the previous context returns, and the stores the
/// last job entered are released.
pub(crate) fn leave_unobserved_job(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Vec<RootId> {
    let outer = {
        let mut shared = shared_state.borrow_mut();
        let state = &mut shared.async_hooks;
        let (id, trigger, stores) = state.job_stack.pop().expect("balanced Promise job scope");
        state.identity.replace_current_async_id(id);
        state.identity.replace_current_trigger_id(trigger);
        state.identity.replace_store_context(stores);
        stores
    };
    take_store_context(shared_state, unobserved_frame(outer))
}

pub(crate) fn restore_job_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    previous_id: u64,
) {
    let mut shared = shared_state.borrow_mut();
    let state = &mut shared.async_hooks;
    let (id, trigger, stores) = state.job_stack.pop().expect("balanced Promise job scope");
    debug_assert_eq!(id, previous_id);
    state.identity.replace_current_async_id(id);
    state.identity.replace_current_trigger_id(trigger);
    state.identity.replace_store_context(stores);
}

pub(crate) fn release_job_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    token: u64,
) -> Vec<RootId> {
    {
        let state = &mut shared_state.borrow_mut().async_hooks;
        if !state.job_resources.is_empty() {
            state.job_resources.remove(&token);
        }
    }
    take_store_context(shared_state, StoreContext::Job(token))
}

/// Forget the triggers of collected promises (`create_promise_context`), observed or not: only
/// a job capturing a live promise reads one. An observed promise's weak entry and destroy
/// hook stay with `prune_promise_resources`.
pub(crate) fn release_promise_contexts(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    contexts: &[quench_runtime::HostExecutionContext],
) {
    let state = &mut shared_state.borrow_mut().async_hooks;
    for context in contexts {
        state.context_triggers.remove(&context.0);
        state.promise_parents.remove(&context.0);
    }
}
