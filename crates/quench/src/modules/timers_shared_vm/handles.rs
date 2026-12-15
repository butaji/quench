//! Timer and immediate handle objects: references, the shared `Timeout` and `Immediate` prototypes and cancellation.

use crate::modules::host_members::define_data;
use super::*;
use crate::modules::handle_state::RefState;
use quench_runtime::{HostWeakRoot, Runtime};
use std::cell::RefCell;
use std::collections::HashMap;

#[path = "handles/prototypes.rs"]
mod prototypes;

/// Which kind of handle an entry belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum HandleKind {
    Timeout,
    Immediate,
}

/// One handle's reference state. `refed` is `None` once a guest Immediate has run or been
/// cleared: Node then clears the handle's ref slot, so `hasRef()` is false and `ref()` and
/// `unref()` do nothing.
struct HandleEntry {
    identity: HostWeakRoot,
    refed: Option<RefState>,
}

/// The reference state of every Timeout and Immediate handle, keyed by kind and scheduler id.
/// An entry lives as long as its handle object, so a fired or cleared handle keeps its last
/// value. The loop's copy of a live timer's state is set through `set_ref`.
#[derive(Default)]
pub(crate) struct HandleRefs {
    entries: HashMap<(HandleKind, u64), HandleEntry>,
}

impl HandleRefs {
    fn insert(&mut self, kind: HandleKind, id: u64, identity: HostWeakRoot, refed: RefState) {
        self.entries.insert(
            (kind, id),
            HandleEntry {
                identity,
                refed: Some(refed),
            },
        );
    }

    /// Whether the handle is referenced. A settled or unknown handle is not.
    pub(crate) fn has_ref(&self, kind: HandleKind, id: u64) -> bool {
        self.entries
            .get(&(kind, id))
            .and_then(|entry| entry.refed)
            .is_some_and(RefState::has_ref)
    }

    /// Writes a new reference state. Returns true when it changed a state that is set.
    fn write(&mut self, kind: HandleKind, id: u64, refed: RefState) -> bool {
        let Some(entry) = self.entries.get_mut(&(kind, id)) else {
            return false;
        };
        match entry.refed {
            Some(current) if current != refed => {
                entry.refed = Some(refed);
                true
            }
            _ => false,
        }
    }

    /// Settles an Immediate. Returns true when it was referenced.
    fn settle(&mut self, id: u64) -> bool {
        self.entries
            .get_mut(&(HandleKind::Immediate, id))
            .and_then(|entry| entry.refed.take())
            .is_some_and(RefState::has_ref)
    }

    /// Whether no handle is tracked.
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The key a handle object stores its scheduler id under.
fn id_key(kind: HandleKind) -> &'static str {
    match kind {
        HandleKind::Timeout => TIMER_ID,
        HandleKind::Immediate => IMMEDIATE_ID,
    }
}

/// Binds a new handle object to its scheduler id and its reference state at creation.
pub(super) fn bind_handle(
    context: &mut NativeContext<'_>,
    handle: RootId,
    kind: HandleKind,
    id: u64,
    refed: bool,
) -> Result<(), RootedError> {
    let identity = context.host_weak_root(handle)?;
    let key = context.string_rooted(id_key(kind));
    let value = context.string_rooted(&id.to_string());
    define_data(context, handle, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)?;
    node_state(context).borrow_mut().timer_handles.insert(
        kind,
        id,
        identity,
        RefState::from(refed),
    );
    Ok(())
}

/// Settles a guest Immediate that ran or was cleared: its entry settles, and the loop releases
/// the reference it held.
pub(crate) fn settle_guest_immediate(shared: &RefCell<crate::host::SharedNodeState>, id: u64) {
    let mut state = shared.borrow_mut();
    if state.timer_handles.settle(id) {
        state.scheduler.transition_shared_immediate_ref(false);
    }
}

/// Releases the entries of handle objects the collector freed.
pub(crate) fn prune(runtime: &mut Runtime<crate::host::NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let dead: Vec<(HandleKind, u64)> = shared
        .borrow()
        .timer_handles
        .entries
        .iter()
        .filter(|(_, entry)| !runtime.host_weak_root_is_live(entry.identity))
        .map(|(key, _)| *key)
        .collect();
    for key in dead {
        let removed = shared.borrow_mut().timer_handles.entries.remove(&key);
        if let Some(entry) = removed {
            runtime.release_host_weak_root(entry.identity);
        }
    }
}

pub(crate) fn timer_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_ref(context, receiver, true, HandleKind::Timeout)
}

pub(crate) fn timer_unref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_ref(context, receiver, false, HandleKind::Timeout)
}

pub(crate) fn immediate_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_ref(context, receiver, true, HandleKind::Immediate)
}

pub(crate) fn immediate_unref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_ref(context, receiver, false, HandleKind::Immediate)
}

/// `ref()` and `unref()`: writes the handle's reference state and, when it changed, tells the
/// loop, which follows the live timer or immediate.
fn set_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    refed: bool,
    kind: HandleKind,
) -> Result<RootId, RootedError> {
    let Some(id) = handle_id(context, receiver, kind)? else {
        return Ok(receiver);
    };
    let refed = RefState::from(refed);
    let shared = node_state(context);
    let mut state = shared.borrow_mut();
    if !state.timer_handles.write(kind, id, refed) {
        return Ok(receiver);
    }
    match kind {
        HandleKind::Timeout => state.scheduler.set_shared_timer_ref(id, refed.has_ref()),
        HandleKind::Immediate => state
            .scheduler
            .transition_shared_immediate_ref(refed.has_ref()),
    }
    Ok(receiver)
}

/// `hasRef()` of a timer or an immediate handle, read from the handle's entry.
pub(crate) fn handle_has_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let mut referenced = false;
    for kind in [HandleKind::Timeout, HandleKind::Immediate] {
        if let Some(id) = handle_id(context, receiver, kind)? {
            referenced = node_state(context).borrow().timer_handles.has_ref(kind, id);
            break;
        }
    }
    Ok(context.boolean(referenced))
}

pub(crate) fn timer_handle_api(
    context: &mut NativeContext<'_>,
) -> Result<TimerHandleApi, RootedError> {
    if let Some(api) = node_state(context).borrow().apis.timer_handle_api {
        return Ok(api);
    }
    // Built on first timer use, with the startup intrinsics in place, so the captured
    // Reflect and String are the originals whatever a script has done to them.
    let api = context.with_startup_intrinsics(prototypes::build_timer_handle_api)?;
    node_state(context).borrow_mut().apis.timer_handle_api = Some(api);
    Ok(api)
}

pub(super) fn timer_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<u64>, RootedError> {
    handle_id(context, handle, HandleKind::Timeout)
}

/// The scheduler id a handle object stores, or `None` when it stores none.
fn handle_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
    kind: HandleKind,
) -> Result<Option<u64>, RootedError> {
    let key = context.string_rooted(id_key(kind));
    let value = context.get_property_rooted(handle, key)?;
    let value = context.string_text(value)?;
    Ok(value.and_then(|value| value.parse::<u64>().ok()))
}

pub(crate) fn clear_timer(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(handle) = args.first().copied() else {
        return Ok(context.undefined());
    };
    let Some(handle) = timer_handle_of(context, handle)? else {
        return Ok(context.undefined());
    };
    if let Some(id) = timer_id(context, handle)? {
        cancel_timer(context, handle, id)?;
    }
    Ok(context.undefined())
}

/// The handle a `clearTimeout` argument names. `None` when it names nothing: `null`,
/// `undefined`, or a primitive alias whose timer is gone.
fn timer_handle_of(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<RootId>, RootedError> {
    if context
        .rooted_value(handle)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        return Ok(None);
    }
    let is_primitive_alias = context
        .rooted_value(handle)
        .is_some_and(|value| value.as_number().is_some())
        || context.string_text(handle)?.is_some();
    if !is_primitive_alias {
        return Ok(Some(handle));
    }
    let api = timer_handle_api(context)?;
    let handle = context.get_property_rooted(api.primitive_registry, handle)?;
    if context
        .rooted_value(handle)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    Ok(Some(handle))
}

/// Cancels a queued timer: its callback is released and its handle marked destroyed.
fn cancel_timer(
    context: &mut NativeContext<'_>,
    handle: RootId,
    id: u64,
) -> Result<(), RootedError> {
    let cancelled = context.null();
    define_data(context, handle, &[(Key::Name(TIMER_CALLBACK), cancelled)], Attrs::ENUMERABLE)?;
    let destroyed = context.boolean(true);
    define_data(context, handle, &[(Key::Name(TIMER_DESTROYED), destroyed)], Attrs::ENUMERABLE)?;
    let undefined = context.undefined();
    primitive_cleanup(context, undefined, &[handle])?;
    let callback = node_state(context)
        .borrow_mut()
        .scheduler
        .cancel_shared_timer(id);
    if let Some(callback) = callback {
        release_callback(context, callback)?;
    }
    let inactive = context.number(-1.0);
    define_data(context, handle, &[(Key::Name(TIMER_DELAY), inactive)], Attrs::ENUMERABLE)
}

pub(crate) fn active_resources(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (timers, immediates) = node_state(context)
        .borrow()
        .scheduler
        .shared_active_timer_counts();
    let mut resources = Vec::with_capacity(timers + immediates);
    for (name, count) in [("Timeout", timers), ("Immediate", immediates)] {
        for _ in 0..count {
            resources.push(context.string_rooted(name));
        }
    }
    context.array_rooted(&resources)
}

/// `Timeout.prototype[Symbol.dispose]`.
pub(crate) fn timer_dispose(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    clear_timer(context, receiver, &[receiver])
}
/// `Immediate.prototype[Symbol.dispose]`.
pub(crate) fn immediate_dispose(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    clear_immediate(context, receiver, &[receiver])
}
/// `Timeout.prototype.close`: clears the timer and returns it.
pub(crate) fn timer_close(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    clear_timer(context, receiver, &[receiver])?;
    Ok(receiver)
}
