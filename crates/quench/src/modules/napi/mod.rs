//! Node-API: native addons loaded with `process.dlopen` call the `napi_*` C ABI that this
//! executable exports (Node 26 `js_native_api.h`/`node_api.h` are the ABI authority).
//!
//! Every value an addon holds is a `napi_value` handle: an index into its environment's
//! handle table naming a root of the shared VM. Handles live in the scope of the call that
//! made them, exactly like V8 local handles: the entry trampolines (module registration,
//! function callbacks, finalizers, async completions) open a scope and close it on return,
//! and `napi_open_handle_scope` nests further scopes inside one call. Calls into JavaScript
//! use the `NativeContext` of the innermost entry, published per thread for the C ABI.
//!
//! JavaScript exceptions raised while an addon runs become the environment's pending
//! exception; the trampoline rethrows it when the addon returns, as Node does.

use crate::modules::js::{node_state, Context};
use quench_runtime::{RootId, RootedError};
use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void, CStr, CString},
    sync::Arc,
};

mod abi;
mod builtins;
mod cleanup;
mod errors;
mod functions;
mod lifecycle;
mod loader;
mod memory;
mod objects;
mod promise;
mod threadsafe;
mod values;
mod work;
/// The event loop's addon source (`host::pollers::napi`).
pub(crate) use work::poll;

pub(crate) use abi::*;
pub(crate) use work::WakeSignal;

pub(crate) fn wake_fd() -> Option<std::os::fd::RawFd> {
    work::wake_fd()
}

/// How many completions have notified the calling thread's wake signal.
pub(crate) fn wake_notifications() -> u64 {
    work::wake_notifications()
}

/// The calling thread's wake signal for cross-thread completions outside N-API.
pub(crate) fn thread_wake() -> std::io::Result<std::sync::Arc<work::WakeSignal>> {
    work::thread_wake()
}

/// Notify a retained wake signal after a completion is visible to its thread.
pub(crate) fn notify_wake(signal: &work::WakeSignal) {
    work::notify_wake(signal);
}

pub(crate) fn wake_signal() -> std::io::Result<Arc<WakeSignal>> {
    work::wake_signal()
}

pub(crate) fn drain_wake() {
    work::drain_wake();
}

/// The environment an addon receives as `napi_env`. One is created per loaded addon module;
/// its address stays fixed for the process lifetime because native code retains it.
pub(crate) struct Env {
    /// Live `napi_value` handles; handle `n` names `handles[n - 1]`.
    handles: RefCell<Vec<RootId>>,
    /// A thrown value waiting for the trampoline to rethrow; retained, not scoped.
    pending_exception: Cell<Option<RootId>>,
    last_error: RefCell<ExtendedErrorInfo>,
    /// The Node-API version the module was built for; selects version-gated behavior.
    module_api_version: i32,
    /// The addon's location as a `file:` URL (`node_api_get_module_file_name`).
    file_url: CString,
    /// Private maps from objects to their wrap records and type tags (retained WeakMaps).
    wraps: RootId,
    type_tags: RootId,
    /// Objects constructed by a class constructor, mapped to its record (V8 signatures).
    template_instances: RootId,
    /// Startup `WeakMap.prototype.set`/`delete`, so guest edits never reach these maps.
    weak_map_set: RootId,
    weak_map_delete: RootId,
    instance_data: Cell<Option<lifecycle::Finalizer>>,
    cleanup_hooks: cleanup::Hooks,
    /// Callback scopes opened and not yet closed (`napi_callback_scope_mismatch`).
    open_callback_scopes: Cell<usize>,
    /// Bytes addons report holding outside the heap (`napi_adjust_external_memory`).
    external_memory: Cell<i64>,
    /// Weakly held targets whose finalizers run once the collector clears them.
    finalizers: RefCell<Vec<lifecycle::WeakFinalizer>>,
    /// Work completed off the VM thread, delivered by the event loop.
    events: Arc<work::EventQueue>,
    /// Outstanding work that keeps the event loop alive.
    pending_async_work: Cell<usize>,
    threadsafe_functions: RefCell<Vec<*mut threadsafe::ThreadsafeFunction>>,
}

thread_local! {
    /// The innermost active entry's context; null outside an addon call.
    static CURRENT: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
    /// Environments created on this VM thread, polled by the event loop.
    static ENVS: RefCell<Vec<*mut Env>> = const { RefCell::new(Vec::new()) };
    /// A module registered by `napi_module_register` while `dlopen` runs its constructors.
    static REGISTERED: Cell<Option<abi::RegisterFunction>> = const { Cell::new(None) };
}

struct CurrentGuard(*mut c_void);

impl Drop for CurrentGuard {
    fn drop(&mut self) {
        let _ = CURRENT.try_with(|current| current.set(self.0));
    }
}

/// Run `body` with the innermost entry's context, clearing `CURRENT` for its duration so
/// no reentrant call can form a second mutable reference to the same `Context`.
fn with_current<R>(body: impl FnOnce(&mut Context<'_>) -> R) -> Option<R> {
    let raw = CURRENT.with(|current| current.replace(std::ptr::null_mut()));
    if raw.is_null() {
        return None;
    }
    let _restore = CurrentGuard(raw);
    // SAFETY: `raw` was published by an active `enter` frame; clearing `CURRENT` while
    // `body` holds `&mut Context` ensures no second mutable reference aliases it.
    Some(body(unsafe { &mut *raw.cast::<Context<'_>>() }))
}

/// The startup `WeakMap` constructor with its `set` and `delete` methods.
fn weak_map_intrinsics(c: &mut Context<'_>) -> Result<(RootId, RootId, RootId), RootedError> {
    let global = c.global_root()?;
    let weak_map = c
        .startup_data_property_rooted(global, "WeakMap")
        .ok_or_else(|| RootedError::host("WeakMap intrinsic is unavailable"))?;
    let prototype = c
        .startup_data_property_rooted(weak_map, "prototype")
        .ok_or_else(|| RootedError::host("WeakMap.prototype intrinsic is unavailable"))?;
    let method = |c: &mut Context<'_>, name| {
        c.startup_data_property_rooted(prototype, name)
            .ok_or_else(|| RootedError::host("WeakMap method intrinsic is unavailable"))
    };
    let (set, delete) = (method(c, "set")?, method(c, "delete")?);
    Ok((weak_map, set, delete))
}

/// The addon's location as a `file:` URL, empty when the path has none.
fn addon_file_url(filename: &str) -> CString {
    url::Url::from_file_path(filename)
        .map(String::from)
        .ok()
        .and_then(|url| CString::new(url).ok())
        .unwrap_or_default()
}

impl Env {
    fn new(
        c: &mut Context<'_>,
        filename: &str,
        module_api_version: i32,
    ) -> Result<*mut Env, RootedError> {
        let (weak_map, set, delete) = weak_map_intrinsics(c)?;
        let wraps = c.construct_rooted(weak_map, weak_map, &[])?;
        let type_tags = c.construct_rooted(weak_map, weak_map, &[])?;
        let template_instances = c.construct_rooted(weak_map, weak_map, &[])?;
        let env = Box::new(Env {
            handles: RefCell::new(Vec::new()),
            pending_exception: Cell::new(None),
            last_error: RefCell::new(ExtendedErrorInfo::default()),
            module_api_version,
            file_url: addon_file_url(filename),
            wraps: c.retain(wraps)?,
            type_tags: c.retain(type_tags)?,
            template_instances: c.retain(template_instances)?,
            weak_map_set: c.retain(set)?,
            weak_map_delete: c.retain(delete)?,
            instance_data: Cell::new(None),
            cleanup_hooks: Default::default(),
            open_callback_scopes: Cell::new(0),
            external_memory: Cell::new(0),
            finalizers: RefCell::new(Vec::new()),
            events: work::new_events().map_err(RootedError::host)?,
            pending_async_work: Cell::new(0),
            threadsafe_functions: RefCell::new(Vec::new()),
        });
        let env = Box::into_raw(env);
        ENVS.with(|envs| envs.borrow_mut().push(env));
        node_state(c).borrow_mut().poll_on(
            crate::host::node_host::PollSlot::Napi,
            |runtime, program, _| work::poll(runtime, program),
        );
        Ok(env)
    }

    /// Publish `value` as a handle in the current scope.
    fn handle(&self, value: RootId) -> NapiValue {
        let mut handles = self.handles.borrow_mut();
        handles.push(value);
        handles.len() as NapiValue
    }

    fn value(&self, handle: NapiValue) -> Result<RootId, Status> {
        let index = (handle as usize).checked_sub(1).ok_or(Status::InvalidArg)?;
        self.handles
            .borrow()
            .get(index)
            .copied()
            .ok_or(Status::InvalidArg)
    }

    /// Make `value` the pending exception, replacing an earlier one.
    fn throw_value(&self, c: &mut Context<'_>, value: RootId) -> Status {
        let retained = c.retain(value).ok();
        if let Some(previous) = self.pending_exception.replace(retained) {
            c.release_root(previous);
        }
        Status::PendingException
    }

    /// Record a JavaScript failure as the pending exception.
    fn fail(&self, c: &mut Context<'_>, error: RootedError) -> Status {
        let exception = match error.exception {
            Some(exception) => Ok(exception),
            None => c.error_rooted(&error.error.to_string()),
        };
        match exception {
            Ok(exception) => self.throw_value(c, exception),
            Err(_) => Status::GenericFailure,
        }
    }

    fn take_exception(&self) -> Option<RootId> {
        self.pending_exception.take()
    }

    /// Whether the module was built for at least Node-API `version`.
    fn module_version_at_least(&self, version: i32) -> bool {
        self.module_api_version >= version
    }
}

/// Turn a JavaScript failure into the pending exception (`napi_pending_exception`).
trait Thrown<T> {
    fn napi(self, env: &Env, c: &mut Context<'_>) -> Result<T, Status>;
}

impl<T> Thrown<T> for Result<T, RootedError> {
    fn napi(self, env: &Env, c: &mut Context<'_>) -> Result<T, Status> {
        self.map_err(|error| env.fail(c, error))
    }
}

struct HandleScopeGuard<'a>(&'a Env, usize);

impl Drop for HandleScopeGuard<'_> {
    fn drop(&mut self) {
        self.0.handles.borrow_mut().truncate(self.1);
    }
}

/// Run an addon entry with `c` published as the current context in a fresh handle scope.
/// `run` returns the addon's result handle; a pending exception becomes the entry's throw.
fn enter(
    c: &mut Context<'_>,
    env: *mut Env,
    run: impl FnOnce(*mut Env) -> NapiValue,
) -> Result<RootId, RootedError> {
    // SAFETY: environments are leaked at creation and never freed.
    let env_ref = unsafe { &*env };
    let _scope = HandleScopeGuard(env_ref, env_ref.handles.borrow().len());
    let result = {
        let previous = CURRENT.with(|current| current.replace((c as *mut Context<'_>).cast()));
        let _current = CurrentGuard(previous);
        run(env)
    };
    let value = (result != NULL_VALUE)
        .then(|| env_ref.value(result).ok())
        .flatten();
    drop(_scope);
    if let Some(exception) = env_ref.take_exception() {
        let error = c.throw(exception);
        c.release_root(exception);
        return Err(error);
    }
    Ok(value.unwrap_or_else(|| c.undefined()))
}

/// The status-returning shape of every exported function: validate the environment, clear
/// the last error, run `body` in the current context and record its status.
fn api(env: *mut Env, body: impl FnOnce(&Env, &mut Context<'_>) -> Result<(), Status>) -> Status {
    // SAFETY: a non-null `napi_env` is an environment created by `Env::new`.
    let Some(env) = (unsafe { env.as_ref() }) else {
        return Status::InvalidArg;
    };
    let status = match with_current(|c| body(env, c)) {
        Some(result) => result.err().unwrap_or(Status::Ok),
        None => Status::CannotRunJs,
    };
    env.last_error.borrow_mut().error_code = status;
    status
}

/// `api` for operations that may run JavaScript: refused while an exception is pending.
fn js_api(
    env: *mut Env,
    body: impl FnOnce(&Env, &mut Context<'_>) -> Result<(), Status>,
) -> Status {
    api(env, |env, c| {
        if env.pending_exception.get().is_some() {
            return Err(Status::PendingException);
        }
        body(env, c)
    })
}

/// Store `value` through an addon's out-parameter.
fn out<T>(target: *mut T, value: T) -> Result<(), Status> {
    // SAFETY: Node-API out-parameters are writable pointers owned by the caller.
    unsafe { target.as_mut() }
        .map(|target| *target = value)
        .ok_or(Status::InvalidArg)
}

/// The bytes of an addon string argument: `length` bytes, or up to NUL for
/// `NAPI_AUTO_LENGTH`; null is valid only for an empty string.
fn c_bytes<'a>(text: *const c_char, length: usize) -> Result<&'a [u8], Status> {
    if text.is_null() {
        return if length == 0 {
            Ok(&[])
        } else {
            Err(Status::InvalidArg)
        };
    }
    if length == AUTO_LENGTH {
        // SAFETY: NAPI_AUTO_LENGTH promises a NUL-terminated string.
        return Ok(unsafe { CStr::from_ptr(text) }.to_bytes());
    }
    if length > i32::MAX as usize {
        return Err(Status::InvalidArg);
    }
    // SAFETY: the caller supplies `length` readable bytes.
    Ok(unsafe { std::slice::from_raw_parts(text.cast::<u8>(), length) })
}

/// An addon UTF-8 string; invalid sequences become U+FFFD as in V8.
fn c_text<'a>(text: *const c_char, length: usize) -> Result<std::borrow::Cow<'a, str>, Status> {
    c_bytes(text, length).map(String::from_utf8_lossy)
}

/// The exported ABI, referenced so the linker keeps every symbol for `dlopen`ed addons.
static EXPORTS: &[&[ExportedSymbol]] = &[
    abi::EXPORTS,
    builtins::EXPORTS,
    cleanup::EXPORTS,
    errors::EXPORTS,
    functions::EXPORTS,
    lifecycle::EXPORTS,
    memory::EXPORTS,
    objects::EXPORTS,
    promise::EXPORTS,
    threadsafe::EXPORTS,
    values::EXPORTS,
    work::EXPORTS,
];

pub(crate) use cleanup::run_cleanup_hooks;
pub(crate) use functions::invoke;
pub(crate) use loader::dlopen;
pub(crate) use promise::promise_executor;
pub(crate) use work::{drain, has_work};

/// The linker interface derives from the same declarations as the C functions.
/// Names are compiler-only; execution support retains just the address table.
pub(crate) fn exported_symbol_names() -> impl Iterator<Item = &'static str> {
    EXPORTS
        .iter()
        .flat_map(|symbols| symbols.iter())
        .map(|symbol| symbol.name)
}

#[cfg(test)]
mod tests;
