//! Thread-safe functions: addon callbacks queued from any thread and delivered on the VM
//! thread through the event loop's `Threadsafe` events.

use super::abi::{node_api, Finalize};
use super::functions::callable;
use super::lifecycle::{finalize, Finalizer};
use super::work::{push, CallJs, Event, Events};
use super::{api, enter, out, Context, Env, NapiValue, Status, Thrown, NULL_VALUE};
use crate::modules::handle_state::RefState;
use quench_runtime::{RootId, RootedError};
use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Condvar, Mutex};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lifecycle {
    Open,
    Closed { aborted: bool },
}

/// Queue state shared with producer threads.
struct ThreadsafeState {
    queue: VecDeque<usize>,
    threads: usize,
    lifecycle: Lifecycle,
    /// A wake event is queued and not yet drained.
    signalled: bool,
}

pub(crate) struct ThreadsafeFunction {
    env: *mut Env,
    function: Cell<Option<RootId>>,
    context: *mut c_void,
    call_js: Option<CallJs>,
    finalize: Finalizer,
    max_queue: usize,
    state: Mutex<ThreadsafeState>,
    space: Condvar,
    pub(super) referenced: Cell<RefState>,
    events: Events,
}

impl ThreadsafeFunction {
    fn lock(&self) -> std::sync::MutexGuard<'_, ThreadsafeState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn signal(&self, state: &mut ThreadsafeState) {
        if !state.signalled {
            state.signalled = true;
            push(
                &self.events,
                Event::Threadsafe((self as *const Self).cast_mut()),
            );
        }
    }
}

fn threadsafe<'a>(function: *mut ThreadsafeFunction) -> Result<&'a ThreadsafeFunction, Status> {
    // SAFETY: a thread-safe function lives until its finalization on the VM thread, which
    // Node-API callers must not race (they hold a thread count until releasing it).
    unsafe { function.as_ref() }.ok_or(Status::InvalidArg)
}

/// Drain a thread-safe function's queue and read its lifecycle: the queued calls, whether
/// it is finished, and whether it was aborted.
fn take_deliveries(tsfn: &ThreadsafeFunction) -> (Vec<usize>, bool, bool) {
    let mut state = tsfn.lock();
    state.signalled = false;
    let items: Vec<usize> = state.queue.drain(..).collect();
    tsfn.space.notify_all();
    let (finished, aborted) = match state.lifecycle {
        Lifecycle::Open => (false, false),
        Lifecycle::Closed { aborted } => (true, aborted),
    };
    (items, finished, aborted)
}

/// Call the stored function of a thread-safe function that has no `call_js` marshaller.
fn call_stored_function(env: *mut Env, env_ref: &Env, handle: NapiValue) {
    let undef = super::with_current(|c| env_ref.handle(c.undefined())).unwrap_or(NULL_VALUE);
    // SAFETY: calling the stored function with handles of this scope.
    let (argv, out) = (std::ptr::null(), std::ptr::null_mut());
    unsafe { super::functions::napi_call_function(env, undef, handle, 0, argv, out) };
}

/// Hand one queued call to the addon inside the entry `enter` opened for `env`.
fn deliver_item(env: *mut Env, tsfn: &ThreadsafeFunction, data: usize) -> NapiValue {
    // SAFETY: the environment is live; `with_current` accesses the context `enter` published.
    let env_ref = unsafe { &*env };
    let target = tsfn.function.get();
    let Some(handle) = super::with_current(|c| {
        target
            .and_then(|target| c.scope_root(target))
            .map_or(NULL_VALUE, |root| env_ref.handle(root))
    }) else {
        return NULL_VALUE;
    };
    match tsfn.call_js {
        // SAFETY: the addon's marshaller receives its context and queued data.
        Some(call_js) => unsafe { call_js(env, handle, tsfn.context, data as *mut c_void) },
        None => call_stored_function(env, env_ref, handle),
    }
    NULL_VALUE
}

/// Node hands undelivered items to call_js without an environment so they can be freed.
fn discard_undelivered(tsfn: &ThreadsafeFunction, items: impl Iterator<Item = usize>) {
    let Some(call_js) = tsfn.call_js else {
        return;
    };
    for data in items {
        unsafe {
            call_js(
                std::ptr::null_mut(),
                NULL_VALUE,
                tsfn.context,
                data as *mut c_void,
            )
        };
    }
}

/// Deliver one thread-safe function's queued calls; finalize it once closed and empty.
pub(super) fn run_threadsafe(
    c: &mut Context<'_>,
    function: *mut ThreadsafeFunction,
) -> Result<(), RootedError> {
    // SAFETY: wake events name live functions; finalization removes them from delivery.
    let tsfn = unsafe { &*function };
    let (items, finished, aborted) = take_deliveries(tsfn);
    let mut items = items.into_iter();
    if !aborted {
        for data in items.by_ref() {
            enter(c, tsfn.env, |env| deliver_item(env, tsfn, data))?;
        }
    }
    if !finished {
        return Ok(());
    }
    discard_undelivered(tsfn, items);
    // SAFETY: environments are leaked at creation.
    let env = unsafe { &*tsfn.env };
    env.threadsafe_functions
        .borrow_mut()
        .retain(|&candidate| candidate != function);
    let result = finalize(c, tsfn.env, tsfn.finalize);
    if let Some(root) = tsfn.function.take() {
        c.release_root(root);
    }
    // SAFETY: closed and removed from delivery; no producer may use it after release.
    drop(unsafe { Box::from_raw(function) });
    result
}

node_api! {
    fn napi_create_threadsafe_function(env: *mut Env, function: NapiValue, _resource: NapiValue, _name: NapiValue, max_queue: usize, threads: usize, finalize_data: *mut c_void, finalize_callback: Finalize, context: *mut c_void, call_js: Option<CallJs>, result: *mut *mut ThreadsafeFunction) -> Status {
        api(env, |env, c| {
            if threads == 0 {
                return Err(Status::InvalidArg);
            }
            let function = if function.is_null() {
                call_js.ok_or(Status::InvalidArg)?;
                None
            } else {
                let function = callable(c, env.value(function)?)?;
                Some(c.retain(function).napi(env, c)?)
            };
            let tsfn = Box::into_raw(Box::new(ThreadsafeFunction {
                env: (env as *const Env).cast_mut(),
                function: Cell::new(function),
                context,
                call_js,
                finalize: Finalizer { callback: finalize_callback, data: finalize_data, hint: context },
                max_queue,
                state: Mutex::new(ThreadsafeState { queue: VecDeque::new(), threads, lifecycle: Lifecycle::Open, signalled: false }),
                space: Condvar::new(),
                referenced: Cell::new(RefState::Referenced),
                events: env.events.clone(),
            }));
            env.threadsafe_functions.borrow_mut().push(tsfn);
            out(result, tsfn)
        })
    }

    fn napi_get_threadsafe_function_context(function: *mut ThreadsafeFunction, result: *mut *mut c_void) -> Status {
        match threadsafe(function) {
            Ok(function) => out(result, function.context).err().unwrap_or(Status::Ok),
            Err(status) => status,
        }
    }

    fn napi_call_threadsafe_function(function: *mut ThreadsafeFunction, data: *mut c_void, blocking: i32) -> Status {
        let Ok(function) = threadsafe(function) else { return Status::InvalidArg };
        let mut state = function.lock();
        loop {
            if matches!(state.lifecycle, Lifecycle::Closed { .. }) || state.threads == 0 {
                return Status::Closing;
            }
            if function.max_queue == 0 || state.queue.len() < function.max_queue {
                break;
            }
            if blocking == 0 {
                return Status::QueueFull;
            }
            state = function.space.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        state.queue.push_back(data as usize);
        function.signal(&mut state);
        Status::Ok
    }

    fn napi_acquire_threadsafe_function(function: *mut ThreadsafeFunction) -> Status {
        let Ok(function) = threadsafe(function) else { return Status::InvalidArg };
        let mut state = function.lock();
        if matches!(state.lifecycle, Lifecycle::Closed { .. }) {
            return Status::Closing;
        }
        state.threads += 1;
        Status::Ok
    }

    fn napi_release_threadsafe_function(function: *mut ThreadsafeFunction, mode: i32) -> Status {
        let Ok(function) = threadsafe(function) else { return Status::InvalidArg };
        let mut state = function.lock();
        if state.threads == 0 {
            return Status::InvalidArg;
        }
        state.threads -= 1;
        // napi_tsfn_abort (1) closes the function at once and refuses further calls.
        if mode == 1 {
            state.lifecycle = Lifecycle::Closed { aborted: true };
        } else if state.threads == 0 && state.lifecycle == Lifecycle::Open {
            state.lifecycle = Lifecycle::Closed { aborted: false };
        }
        if matches!(state.lifecycle, Lifecycle::Closed { .. }) {
            function.space.notify_all();
            function.signal(&mut state);
        }
        Status::Ok
    }

    fn napi_ref_threadsafe_function(env: *mut Env, function: *mut ThreadsafeFunction) -> Status {
        api(env, |_, _| threadsafe(function).map(|function| function.referenced.set(RefState::Referenced)))
    }

    fn napi_unref_threadsafe_function(env: *mut Env, function: *mut ThreadsafeFunction) -> Status {
        api(env, |_, _| threadsafe(function).map(|function| function.referenced.set(RefState::Unreferenced)))
    }
}
