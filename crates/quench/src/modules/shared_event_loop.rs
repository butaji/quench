//! Scheduler queues and callbacks owned by the shared Node host.

use crate::modules::js::node_state;
use quench_runtime::{NativeContext, RootId, RootedError};
use std::collections::{HashMap, HashSet, VecDeque};

#[path = "shared_event_loop/timers.rs"]
mod timers;

/// Callback queues and scheduler state for the shared Node host.
pub struct SharedEventLoop {
    shared: SharedCallbacks,
}

/// Async identity and retained resource owned by one queued operation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CallbackLifetime {
    Operation,
    Resource,
}
pub struct CallbackExecution {
    pub lifetime: CallbackLifetime,
    pub optional_callback: Option<RootId>,
    pub id: u64,
    pub resource: RootId,
}

/// Retained invocation view; resource-owned mutable slots remain canonical.
pub struct SharedCallback {
    pub execution: Option<CallbackExecution>,
    pub callback: quench_runtime::RootId,
    pub receiver: quench_runtime::RootId,
    pub args: Vec<quench_runtime::RootId>,
}

/// A TickObject's own slots, which `processTicksAndRejections` reads when the tick runs.
static TICK_OBJECT_FIELDS: [&str; 2] = ["callback", "args"];

/// Retain a native-context callback into Node's canonical next-tick queue.
pub(crate) fn queue_next_tick(
    context: &mut NativeContext<'_>,
    callback: RootId,
    receiver: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let values = if args.is_empty() {
        context.undefined()
    } else {
        context.array_rooted(args)?
    };
    let resource = context.record_rooted(false, &TICK_OBJECT_FIELDS, &[callback, values])?;
    let id = super::async_hooks_shared_vm::create_context(&node_state(context));
    super::async_hooks_shared_vm::emit_init(context, resource, "TickObject", id)?;
    let execution = Some(CallbackExecution {
        lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
        optional_callback: None,
        id,
        resource: context.retain(resource)?,
    });
    let invocation = tick_invocation(context, receiver)?;
    let callback = context.retain(invocation)?;
    let receiver = context.retain(resource)?;
    node_state(context)
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(SharedCallback {
            execution,
            callback,
            receiver,
            args: Vec::new(),
        });
    Ok(())
}

/// The invocation view a tick calls through. The job object owns the mutable callback and
/// argument slots; the retained callable is never exposed to guest code, as for Timeout
/// handles, so every tick without a receiver shares one.
fn tick_invocation(
    context: &mut NativeContext<'_>,
    receiver: RootId,
) -> Result<RootId, RootedError> {
    let receiverless = context
        .rooted_value(receiver)
        .is_some_and(|value| value.is_undefined());
    let shared = node_state(context);
    let cached = receiverless
        .then(|| shared.borrow().tick_invocation)
        .flatten();
    match cached {
        Some(invocation) => Ok(invocation),
        None => {
            let invocation = context.host_function_with_data(
                crate::host::shared_vm::operation!("asyncTickInvoke"),
                receiver,
            )?;
            if receiverless {
                shared.borrow_mut().tick_invocation = Some(context.retain(invocation)?);
            }
            Ok(invocation)
        }
    }
}

/// Node's `processTicksAndRejections` step for one tick: read the TickObject's current
/// `callback` and `args` slots, then call the callback with the arguments `args.length` and
/// its elements give, as `callback(...args)` does for the array the tick queued.
pub(crate) fn invoke_tick(
    context: &mut NativeContext<'_>,
    resource: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let receiver = context.host_function_data()?;
    let callback = context.get_named_property_rooted(resource, "callback")?;
    let args = context.get_named_property_rooted(resource, "args")?;
    if context
        .rooted_value(args)
        .is_some_and(|value| value.is_undefined())
    {
        return context.call_rooted(callback, receiver, &[]);
    }
    let values = context.array_like_values_rooted(args)?;
    context.call_rooted(callback, receiver, &values)
}

struct SharedCallbacks {
    next_ticks: VecDeque<SharedCallback>,
    immediates: VecDeque<SharedImmediate>,
    /// Host polls of pool work still running (`park_shared_native_immediate`), and the wake
    /// count (`napi::wake_notifications`) they were last released under.
    parked: Vec<SharedImmediate>,
    released_under: u64,
    next_immediate_id: u64,
    /// Node's Immediate ref count is an aliased Uint32 and follows ref/unref
    /// transitions, not the reflectable per-handle Symbol slot.
    immediate_ref_count: u32, // AUDIT(TOD-2543 #62) open work order (do it, then delete this comment; never delete it unfixed): replace with one RefState owned by the loop, and name the immediate-ref latch as its own state machine; delete this counter.
    /// Node toggles the host's Immediate reference only at counter zero
    /// crossings; wrapping can make this differ from `immediate_ref_count`.
    immediate_ref_latch: bool,
    timers: VecDeque<SharedTimer>,
    next_timer_id: u64,
    /// Live scheduler projections of each timer handle's private `refed` slot.
    firing_timers: HashMap<u64, SharedFiringTimer>,
    cancelled_timers: HashSet<u64>,
    exiting: bool, // AUDIT(TOD-2543 #30) open work order (do it, then delete this comment; never delete it unfixed): replace with one state enum Running -> Exiting(origin) -> Terminated; delete this bool.
}

struct SharedFiringTimer {
    refed: bool,
    refreshed_due: Option<std::time::Instant>,
    repeat_started: Option<std::time::Instant>,
}

pub struct SharedImmediate {
    pub id: u64,
    pub owner: SharedImmediateOwner,
    pub callback: SharedCallback,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SharedImmediateOwner {
    Guest,
    Host,
}

pub struct SharedTimer {
    pub id: u64,
    pub due: std::time::Instant,
    pub interval: Option<std::time::Duration>,
    /// Live scheduler projection of the handle's canonical private ref bit.
    pub refed: bool, // AUDIT(TOD-2543 #62) open work order (do it, then delete this comment; never delete it unfixed): drop this flag and read the timer's RefState from the loop instead.
    pub callback: SharedCallback,
}

const FIRST_SHARED_IMMEDIATE_ID: u64 = 1;

impl Default for SharedCallbacks {
    fn default() -> Self {
        Self {
            next_ticks: VecDeque::new(),
            immediates: VecDeque::new(),
            parked: Vec::new(),
            released_under: 0,
            next_immediate_id: FIRST_SHARED_IMMEDIATE_ID,
            immediate_ref_count: 0,
            immediate_ref_latch: false,
            timers: VecDeque::new(),
            next_timer_id: FIRST_SHARED_IMMEDIATE_ID,
            firing_timers: HashMap::new(),
            cancelled_timers: HashSet::new(),
            exiting: false,
        }
    }
}

impl Default for SharedEventLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedEventLoop {
    pub fn new() -> Self {
        Self {
            shared: SharedCallbacks::default(),
        }
    }

    pub fn queue_shared_next_tick(&mut self, callback: SharedCallback) {
        if !self.shared.exiting {
            self.shared.next_ticks.push_back(callback);
        }
    }

    pub fn reserve_shared_immediate_id(&mut self) -> Option<u64> {
        let id = self.shared.next_immediate_id;
        self.shared.next_immediate_id = id.checked_add(1)?;
        Some(id)
    }

    pub fn queue_shared_immediate(
        &mut self,
        id: u64,
        owner: SharedImmediateOwner,
        callback: SharedCallback,
    ) {
        if owner == SharedImmediateOwner::Guest {
            self.transition_shared_immediate_ref(true);
        }
        self.shared.immediates.push_back(SharedImmediate {
            id,
            owner,
            callback,
        });
    }

    /// Parks a host poll of work on the native pool. It is not an immediate the check phase
    /// drains (`take_shared_native_immediate` takes host immediates queued while it runs, so a
    /// poll that queued itself again spun the loop, starving its timers and I/O, until the work
    /// finished): it waits until the pool notifies a completion (`release_parked_immediates`).
    pub fn park_shared_native_immediate(&mut self, id: u64, callback: SharedCallback) {
        self.shared.parked.push(SharedImmediate {
            id,
            owner: SharedImmediateOwner::Host,
            callback,
        });
    }

    /// Queues the parked polls when the pool has notified a completion since they were last
    /// released (`notified`, the thread's wake count). A poll and the parking it does on finding
    /// its work unfinished run in one call, so no completion falls between them.
    pub fn release_parked_immediates(&mut self, notified: u64) {
        if notified == self.shared.released_under {
            return;
        }
        self.shared.released_under = notified;
        self.shared.immediates.extend(self.shared.parked.drain(..));
    }

    /// Whether a host poll waits on pool work (`park_shared_native_immediate`).
    pub fn has_parked_immediates(&self) -> bool {
        !self.shared.parked.is_empty()
    }

    pub fn shared_active_timer_counts(&self) -> (usize, usize) {
        let timers = self
            .shared
            .timers
            .iter()
            .filter(|timer| timer.refed)
            .count()
            + self
                .shared
                .firing_timers
                .iter()
                .filter(|(id, refed)| refed.refed && !self.shared.cancelled_timers.contains(id))
                .count();
        (timers, self.shared.immediate_ref_count as usize)
    }

    pub fn shared_guest_immediate_handles(&self) -> Vec<(u64, quench_runtime::RootId)> {
        self.shared
            .immediates
            .iter()
            .filter(|immediate| immediate.owner == SharedImmediateOwner::Guest)
            .map(|immediate| (immediate.id, immediate.callback.receiver))
            .collect()
    }

    pub fn transition_shared_immediate_ref(&mut self, refed: bool) {
        if refed {
            let was_zero = self.shared.immediate_ref_count == 0;
            self.shared.immediate_ref_count = self.shared.immediate_ref_count.wrapping_add(1);
            if was_zero {
                self.shared.immediate_ref_latch = true;
            }
        } else {
            self.shared.immediate_ref_count = self.shared.immediate_ref_count.wrapping_sub(1);
            if self.shared.immediate_ref_count == 0 {
                self.shared.immediate_ref_latch = false;
            }
        }
    }

    pub fn shared_immediate_cutoff(&self) -> Option<u64> {
        self.shared.next_immediate_id.checked_sub(1)
    }

    pub fn take_shared_immediate_through(&mut self, cutoff: u64) -> Option<SharedImmediate> {
        let index = self
            .shared
            .immediates
            .iter()
            .position(|immediate| immediate.id <= cutoff)?;
        self.shared.immediates.remove(index)
    }

    pub fn take_shared_native_immediate(&mut self) -> Option<SharedImmediate> {
        let index = self
            .shared
            .immediates
            .iter()
            .position(|immediate| immediate.owner == SharedImmediateOwner::Host)?;
        self.shared.immediates.remove(index)
    }

    pub fn take_all_shared_immediates(&mut self) -> Vec<SharedImmediate> {
        let parked = std::mem::take(&mut self.shared.parked);
        std::mem::take(&mut self.shared.immediates)
            .into_iter()
            .chain(parked)
            .collect()
    }

    pub fn cancel_shared_guest_immediate(&mut self, id: u64) -> Option<SharedImmediate> {
        let index = self
            .shared
            .immediates
            .iter()
            .position(|item| item.id == id && item.owner == SharedImmediateOwner::Guest)?;
        self.shared.immediates.remove(index)
    }

    pub fn has_refed_shared_immediates(&self) -> bool {
        self.shared.immediate_ref_latch
            || self
                .shared
                .immediates
                .iter()
                .any(|immediate| immediate.owner == SharedImmediateOwner::Host)
    }

    pub fn discard_unreferenced_shared_immediates(&mut self) -> Vec<SharedCallback> {
        let mut retained = VecDeque::new();
        let mut released = Vec::new();
        for immediate in std::mem::take(&mut self.shared.immediates) {
            if immediate.owner == SharedImmediateOwner::Host {
                retained.push_back(immediate);
            } else {
                released.push(immediate.callback);
            }
        }
        self.shared.immediates = retained;
        released
    }

    pub fn take_shared_next_tick(&mut self) -> Option<SharedCallback> {
        self.shared.next_ticks.pop_front()
    }

    pub fn has_shared_next_ticks(&self) -> bool {
        !self.shared.next_ticks.is_empty()
    }

    pub fn shared_is_exiting(&self) -> bool {
        self.shared.exiting
    }

    pub fn begin_shared_exit(&mut self) -> bool {
        if self.shared.exiting {
            return false; // AUDIT(TOD-2543 #30) open work order (do it, then delete this comment; never delete it unfixed): make this the single Running -> Exiting(origin) transition; both callers pass their origin.
        }
        self.shared.exiting = true;
        true
    }

    pub fn reset_shared(&mut self) {
        self.shared = SharedCallbacks::default();
    }

    pub(crate) fn reset_cached_vm_roots(&mut self) {
        self.shared.next_ticks.clear();
        self.shared.immediates.clear();
        self.shared.timers.clear();
        self.shared.firing_timers.clear();
        self.shared.cancelled_timers.clear();
        self.shared.immediate_ref_count = 0;
        self.shared.immediate_ref_latch = false;
    }
}

/// Resolve a native mutable callback slot without inventing a guest wrapper.
pub(crate) fn optional_callback(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = context.get_property_rooted(receiver, args[0])?;
    if context.is_callable_rooted(callback)? {
        Ok(callback)
    } else {
        Ok(context.undefined())
    }
}

impl SharedEventLoop {
    /// Whether nothing is scheduled (`startup_snapshot`); the identifier counters carry over
    /// in no handle, so a restored process numbers from its own.
    pub(crate) fn snapshot_quiescent(&self) -> bool {
        let SharedCallbacks {
            next_ticks,
            immediates,
            parked,
            released_under: _,
            next_immediate_id: _,
            immediate_ref_count,
            immediate_ref_latch,
            timers,
            next_timer_id: _,
            firing_timers,
            cancelled_timers,
            exiting,
        } = &self.shared;
        next_ticks.is_empty()
            && immediates.is_empty()
            && parked.is_empty()
            && *immediate_ref_count == 0
            && !immediate_ref_latch
            && timers.is_empty()
            && firing_timers.is_empty()
            && cancelled_timers.is_empty()
            && !exiting
    }
}
