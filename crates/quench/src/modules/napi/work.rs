//! Asynchronous Node-API: async work on the shared pool and the event-loop source that
//! delivers the completions of work and thread-safe functions on the VM thread.
//!
//! Other threads never touch the VM. They append `Event`s to their environment's queue;
//! the event loop's `poll` drains them through the `napiDrain` operation, one addon entry
//! per event, so each completion runs with its own handle scope and exception routing.

use super::abi::node_api;
use super::functions::call;
use super::lifecycle::{collected, finalize, Finalizer};
use super::threadsafe::{run_threadsafe, ThreadsafeFunction};
use super::{api, enter, js_api, out, Context, Env, NapiValue, Status, ENVS, NULL_VALUE};
use crate::host::NodeHost;
use quench_runtime::{RootId, RootedError};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
#[cfg(not(target_os = "linux"))]
use std::io::{Read, Write};
#[cfg(not(target_os = "linux"))]
use std::os::fd::AsRawFd;
use std::os::fd::RawFd;
#[cfg(not(target_os = "linux"))]
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

type Execute = unsafe extern "C" fn(*mut Env, *mut c_void);
type Complete = unsafe extern "C" fn(*mut Env, Status, *mut c_void);
pub(super) type CallJs = unsafe extern "C" fn(*mut Env, NapiValue, *mut c_void, *mut c_void);

/// Work delivered to the VM thread.
pub(crate) enum Event {
    WorkComplete(*mut AsyncWork),
    Threadsafe(*mut ThreadsafeFunction),
    Finalize(Finalizer),
    Uncaught(RootId),
}
// SAFETY: events carry addresses owned by their environment; only the VM thread
// dereferences them, after the producing thread has published its writes via the lock.
unsafe impl Send for Event {}

pub(super) type Events = Arc<EventQueue>;

pub(super) struct EventQueue {
    pub(super) queue: Mutex<VecDeque<Event>>,
    wake: Arc<WakeSignal>,
}

pub(crate) struct WakeSignal {
    /// How many times the signal was notified: a parked poll (`park_shared_native_immediate`)
    /// runs again once this moves past the count it was parked under.
    notified: AtomicU64,
    #[cfg(target_os = "linux")]
    fd: RawFd,
    #[cfg(not(target_os = "linux"))]
    reader: Mutex<UnixStream>,
    #[cfg(not(target_os = "linux"))]
    writer: Mutex<UnixStream>,
}

impl WakeSignal {
    pub(crate) fn new() -> std::io::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: eventfd owns no pointers; the descriptor stays live with this signal.
            let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self {
                notified: AtomicU64::new(0),
                fd,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let (reader, writer) = UnixStream::pair()?;
            reader.set_nonblocking(true)?;
            writer.set_nonblocking(true)?;
            Ok(Self {
                notified: AtomicU64::new(0),
                reader: Mutex::new(reader),
                writer: Mutex::new(writer),
            })
        }
    }

    pub(crate) fn notify(&self) {
        self.notified.fetch_add(1, Ordering::Release);
        #[cfg(target_os = "linux")]
        {
            let value: u64 = 1;
            // SAFETY: `fd` is a live eventfd and `value` is its required eight-byte payload.
            loop {
                let written = unsafe {
                    libc::write(
                        self.fd,
                        (&value as *const u64).cast(),
                        std::mem::size_of::<u64>(),
                    )
                };
                if written >= 0
                    || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
                {
                    break;
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writer.write(&[1]);
        }
    }

    pub(crate) fn raw_fd(&self) -> RawFd {
        #[cfg(target_os = "linux")]
        {
            self.fd
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.reader
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_raw_fd()
        }
    }

    pub(crate) fn drain(&self) {
        #[cfg(target_os = "linux")]
        {
            let mut value = 0u64;
            loop {
                // SAFETY: `fd` is a live eventfd and `value` is an eight-byte output buffer.
                let read = unsafe {
                    libc::read(
                        self.fd,
                        (&mut value as *mut u64).cast(),
                        std::mem::size_of::<u64>(),
                    )
                };
                if read == std::mem::size_of::<u64>() as isize {
                    continue;
                }
                if read < 0
                    && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
                {
                    continue;
                }
                break;
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let mut reader = self.reader.lock().unwrap_or_else(|e| e.into_inner());
            let mut bytes = [0; 256];
            loop {
                match reader.read(&mut bytes) {
                    Ok(0) => break,
                    Ok(_) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for WakeSignal {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of `fd`.
        unsafe { libc::close(self.fd) };
    }
}

thread_local! {
    static WAKE_SIGNAL: RefCell<Option<Arc<WakeSignal>>> = const { RefCell::new(None) };
}

/// The calling thread's wake signal, created on first use. A producer that
/// completes work for this thread retains the returned handle and notifies it
/// after publishing the completion, so the event loop wakes without waiting for
/// the poll interval.
pub(crate) fn thread_wake() -> std::io::Result<Arc<WakeSignal>> {
    wake_signal()
}

/// Wake the thread that owns `signal` after a cross-thread completion.
pub(crate) fn notify_wake(signal: &WakeSignal) {
    signal.notify();
}

pub(crate) fn wake_signal() -> std::io::Result<Arc<WakeSignal>> {
    WAKE_SIGNAL.with(|slot| {
        if let Some(signal) = slot.borrow().as_ref() {
            return Ok(Arc::clone(signal));
        }
        let signal = Arc::new(WakeSignal::new()?);
        *slot.borrow_mut() = Some(Arc::clone(&signal));
        Ok(signal)
    })
}

pub(super) fn new_events() -> Result<Events, String> {
    let wake = wake_signal().map_err(|error| error.to_string())?;
    Ok(Arc::new(EventQueue {
        queue: Mutex::new(VecDeque::new()),
        wake,
    }))
}

pub(super) fn push(events: &Events, event: Event) {
    events
        .queue
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(event);
    events.wake.notify();
}

pub(crate) fn wake_fd() -> Option<RawFd> {
    WAKE_SIGNAL.with(|slot| slot.borrow().as_ref().map(|signal| signal.raw_fd()))
}

/// How many times the calling thread's wake signal was notified (`WakeSignal::notified`).
pub(crate) fn wake_notifications() -> u64 {
    WAKE_SIGNAL.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(0, |signal| signal.notified.load(Ordering::Acquire))
    })
}

pub(crate) fn drain_wake() {
    WAKE_SIGNAL.with(|slot| {
        if let Some(signal) = slot.borrow().as_ref() {
            signal.drain();
        }
    });
}

/// The lifecycle of an async work item.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkState {
    Idle,
    Queued,
    Running,
    Done,
    Cancelled,
}

pub(crate) struct AsyncWork {
    env: *mut Env,
    execute: Execute,
    complete: Option<Complete>,
    data: *mut c_void,
    state: AtomicU8,
    events: Events,
}

impl AsyncWork {
    fn transition(&self, from: WorkState, to: WorkState) -> bool {
        self.state
            .compare_exchange(from as u8, to as u8, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

struct SendWork(*mut AsyncWork);
// SAFETY: the item outlives its execution; the pool thread only runs `execute`.
unsafe impl Send for SendWork {}

/// Raise `error` as an uncaught exception from the event loop, as Node's
/// `napi_fatal_exception` does.
pub(super) fn report_uncaught(env: &Env, c: &mut Context<'_>, error: RootId) {
    if let Ok(error) = c.retain(error) {
        push(&env.events, Event::Uncaught(error));
    }
}

node_api! {
    fn napi_create_async_work(env: *mut Env, _resource: NapiValue, _name: NapiValue, execute: Option<Execute>, complete: Option<Complete>, data: *mut c_void, result: *mut *mut AsyncWork) -> Status {
        api(env, |env, _| {
            let execute = execute.ok_or(Status::InvalidArg)?;
            let work = AsyncWork {
                env: (env as *const Env).cast_mut(),
                execute,
                complete,
                data,
                state: AtomicU8::new(WorkState::Idle as u8),
                events: env.events.clone(),
            };
            out(result, Box::into_raw(Box::new(work)))
        })
    }

    fn napi_delete_async_work(env: *mut Env, work: *mut AsyncWork) -> Status {
        api(env, |_, _| {
            if work.is_null() {
                return Err(Status::InvalidArg);
            }
            // SAFETY: deleting ends the item's lifetime; callers delete only idle items.
            drop(unsafe { Box::from_raw(work) });
            Ok(())
        })
    }

    fn napi_queue_async_work(env: *mut Env, work: *mut AsyncWork) -> Status {
        api(env, |env, _| {
            // SAFETY: a live item created by `napi_create_async_work`.
            let item = unsafe { work.as_ref() }.ok_or(Status::InvalidArg)?;
            if !item.transition(WorkState::Idle, WorkState::Queued)
                && !item.transition(WorkState::Done, WorkState::Queued)
                && !item.transition(WorkState::Cancelled, WorkState::Queued)
            {
                return Err(Status::GenericFailure);
            }
            env.pending_async_work.set(env.pending_async_work.get() + 1);
            let job = SendWork(work);
            crate::modules::native_work::submit(move || {
                let job = job;
                // SAFETY: the item stays alive until its completion is delivered.
                let item = unsafe { &*job.0 };
                if item.transition(WorkState::Queued, WorkState::Running) {
                    unsafe { (item.execute)(item.env, item.data) };
                    item.state.store(WorkState::Done as u8, Ordering::Release);
                    push(&item.events, Event::WorkComplete(job.0));
                }
            })
            .map_err(|_| Status::GenericFailure)
        })
    }

    fn napi_cancel_async_work(env: *mut Env, work: *mut AsyncWork) -> Status {
        api(env, |_, _| {
            // SAFETY: a live item created by `napi_create_async_work`.
            let item = unsafe { work.as_ref() }.ok_or(Status::InvalidArg)?;
            if !item.transition(WorkState::Queued, WorkState::Cancelled) {
                return Err(Status::GenericFailure);
            }
            push(&item.events, Event::WorkComplete(work));
            Ok(())
        })
    }

    fn napi_make_callback(env: *mut Env, _context: *mut c_void, receiver: NapiValue, function: NapiValue, argc: usize, argv: *const NapiValue, result: *mut NapiValue) -> Status {
        js_api(env, |env, c| call(env, c, receiver, function, argc, argv, result))
    }

    fn napi_async_init(env: *mut Env, _resource: NapiValue, _name: NapiValue, result: *mut *mut c_void) -> Status {
        api(env, |env, _| out(result, (env as *const Env).cast_mut().cast()))
    }

    fn napi_async_destroy(env: *mut Env, _context: *mut c_void) -> Status {
        api(env, |_, _| Ok(()))
    }
}

fn next_event() -> Option<(*mut Env, Event)> {
    ENVS.with(|envs| {
        envs.borrow().iter().find_map(|&env| {
            // SAFETY: environments are leaked at creation.
            let env_ref = unsafe { &*env };
            let event = env_ref
                .events
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop_front();
            event.map(|event| (env, event))
        })
    })
}

/// `napiDrain`: deliver one pending event or collected finalizer; `true` when one ran.
pub(crate) fn drain(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    if let Some((env, event)) = next_event() {
        match event {
            Event::WorkComplete(work) => {
                // SAFETY: the item is live until its completion is delivered.
                let item = unsafe { &*work };
                // SAFETY: environments are leaked at creation.
                let env_ref = unsafe { &*env };
                env_ref
                    .pending_async_work
                    .set(env_ref.pending_async_work.get().saturating_sub(1));
                let status = if item.state.load(Ordering::Acquire) == WorkState::Cancelled as u8 {
                    Status::Cancelled
                } else {
                    Status::Ok
                };
                if let Some(complete) = item.complete {
                    let data = item.data;
                    enter(c, env, |env| {
                        // SAFETY: the addon's completion receives its status and data.
                        unsafe { complete(env, status, data) };
                        NULL_VALUE
                    })?;
                }
            }
            Event::Threadsafe(function) => run_threadsafe(c, function)?,
            Event::Finalize(finalizer) => finalize(c, env, finalizer)?,
            Event::Uncaught(error) => {
                let thrown = c.throw(error);
                c.release_root(error);
                return Err(thrown);
            }
        }
        return Ok(c.boolean(true));
    }
    let envs: Vec<*mut Env> = ENVS.with(|envs| envs.borrow().clone());
    for env in envs {
        // SAFETY: environments are leaked at creation.
        let ready = collected(unsafe { &*env }, c);
        if !ready.is_empty() {
            for finalizer in ready {
                finalize(c, env, finalizer)?;
            }
            return Ok(c.boolean(true));
        }
    }
    Ok(c.boolean(false))
}

/// Whether addon work keeps the event loop alive: queued async work, referenced open
/// thread-safe functions, or undelivered events.
pub(crate) fn has_work() -> bool {
    ENVS.with(|envs| {
        envs.borrow().iter().any(|&env| {
            // SAFETY: environments are leaked at creation.
            let env = unsafe { &*env };
            env.pending_async_work.get() > 0
                || !env
                    .events
                    .queue
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_empty()
                || env.threadsafe_functions.borrow().iter().any(|&function| {
                    // SAFETY: listed functions are live until finalized and removed.
                    unsafe { &*function }.referenced.get()
                })
        })
    })
}

/// Event-loop source: deliver pending addon events; `true` when any ran.
pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    drain_wake();
    if ENVS.with(|envs| envs.borrow().is_empty()) {
        return Ok(false);
    }
    crate::modules::process_shared_vm::deliver_each(
        runtime,
        program,
        crate::host::shared_vm::operation!("napiDrain"),
    )
}
