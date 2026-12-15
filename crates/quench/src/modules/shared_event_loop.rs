//! Scheduler queues and callbacks owned by the shared Node host.

use crate::modules::handle_state::RefState;
use crate::modules::js::node_state;
use quench_runtime::{NativeContext, RootId, RootedError};
use std::collections::{BTreeMap, HashMap, VecDeque};
use crate::host::shared_vm::operation;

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

impl CallbackExecution {
    /// The execution of operation `id`, whose resource lives until its callback has run.
    pub fn operation(optional_callback: Option<RootId>, id: u64, resource: RootId) -> Self {
        Self {
            lifetime: CallbackLifetime::Operation,
            optional_callback,
            id,
            resource,
        }
    }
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
    let execution = Some(CallbackExecution::operation(None, id, context.retain(resource)?));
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
        .then(|| shared.borrow().apis.tick_invocation)
        .flatten();
    match cached {
        Some(invocation) => Ok(invocation),
        None => {
            let invocation = context.host_function_with_data(
                operation!("asyncTickInvoke"),
                receiver,
            )?;
            if receiverless {
                shared.borrow_mut().apis.tick_invocation = Some(context.retain(invocation)?);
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
    next_immediate_id: u64,
    immediate_ref: ImmediateRefState,
    /// The queued timers in firing order, each with its ref state.
    queued_timers: BTreeMap<TimerPlace, QueuedTimer>,
    /// Each live timer's lifecycle state, by id.
    timer_states: HashMap<u64, TimerState>,
    /// The ids in `TimerState::Firing`: the few whose callbacks are running.
    firing_timer_ids: Vec<u64>,
    /// How many queued timers are ref'd.
    refed_queued_timers: usize,
    next_timer_sequence: u64,
    next_timer_id: u64,
    exit_phase: ExitPhase,
}

/// Whether the shared host is running, or exiting from the origin that began the exit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExitPhase {
    Running,
    Exiting(ExitEventOrigin),
}

/// What began an exit: an explicit exit, the loop running out of work, or a fatal exception.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExitEventOrigin {
    Explicit,
    Natural,
    Fatal,
}

/// A queued timer's place in firing order: its due time, then the sequence it was queued in,
/// as libuv's timer heap orders timers.
type TimerPlace = (std::time::Instant, u64);

/// A timer's lifecycle: queued at its place in firing order, or firing while its callback runs.
/// A queued timer's ref state travels with it in the queue.
enum TimerState {
    Queued { place: TimerPlace },
    Firing(SharedFiringTimer),
}

/// A queued timer with the loop's copy of its handle's ref state.
struct QueuedTimer {
    timer: SharedTimer,
    refed: RefState,
}

/// A firing timer: the loop's copy of its handle's ref state, kept by `set_shared_timer_ref`,
/// and what its callback did to it (a refresh, an interval's restart, a cancellation).
struct SharedFiringTimer {
    refed: RefState,
    refreshed_due: Option<std::time::Instant>,
    repeat_started: Option<std::time::Instant>,
    cancelled: bool,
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
    /// A host poll of a native worker's completion: it runs once per check phase, and running
    /// it is no progress, so the loop waits for the worker's wake instead of spinning on it.
    Worker,
}

impl SharedImmediateOwner {
    /// Whether the host owns the immediate: it keeps the loop alive and runs ahead of the
    /// guest's in the check phase.
    pub fn is_host(self) -> bool {
        self != Self::Guest
    }
}

pub struct SharedTimer {
    pub id: u64,
    pub due: std::time::Instant,
    pub interval: Option<std::time::Duration>,
    pub callback: SharedCallback,
}

/// The latch that holds Node's host Immediate reference. Node toggles it only when the
/// count leaves or returns to zero.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ImmediateLatch {
    #[default]
    Released,
    Held,
}

/// Node's Immediate reference count (`kRefCount`, an aliased Uint32 that follows ref/unref
/// transitions, not the reflectable per-handle Symbol slot) and the latch its zero crossings
/// toggle. Wrapping can leave the count at zero with the latch held, so the latch is its own
/// state rather than a function of the count.
#[derive(Clone, Copy, Default)]
struct ImmediateRefState {
    count: u32,
    latch: ImmediateLatch,
}

impl ImmediateRefState {
    /// Node's `incRefCount`: the count leaving zero holds the latch.
    fn ref_up(self) -> Self {
        let latch = if self.count == 0 {
            ImmediateLatch::Held
        } else {
            self.latch
        };
        Self {
            count: self.count.wrapping_add(1),
            latch,
        }
    }

    /// Node's `decRefCount`: the count reaching zero releases the latch.
    fn ref_down(self) -> Self {
        let count = self.count.wrapping_sub(1);
        let latch = if count == 0 {
            ImmediateLatch::Released
        } else {
            self.latch
        };
        Self { count, latch }
    }
}

const FIRST_SHARED_IMMEDIATE_ID: u64 = 1;

impl Default for SharedCallbacks {
    fn default() -> Self {
        Self {
            next_ticks: VecDeque::new(),
            immediates: VecDeque::new(),
            next_immediate_id: FIRST_SHARED_IMMEDIATE_ID,
            immediate_ref: ImmediateRefState::default(),
            queued_timers: BTreeMap::new(),
            timer_states: HashMap::new(),
            firing_timer_ids: Vec::new(),
            refed_queued_timers: 0,
            next_timer_sequence: 0,
            next_timer_id: FIRST_SHARED_IMMEDIATE_ID,
            exit_phase: ExitPhase::Running,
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
        if !self.shared_is_exiting() {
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

    pub fn shared_active_timer_counts(&self) -> (usize, usize) {
        let firing = self
            .firing_timers()
            .filter(|timer| timer.refed.has_ref() && !timer.cancelled)
            .count();
        (
            self.shared.refed_queued_timers + firing,
            self.shared.immediate_ref.count as usize,
        )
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
        let state = self.shared.immediate_ref;
        self.shared.immediate_ref = if refed {
            state.ref_up()
        } else {
            state.ref_down()
        };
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

    /// The next host immediate queued no later than `cutoff`: one a host immediate queues runs
    /// in the next check phase, as libuv's check handles do.
    pub fn take_shared_native_immediate_through(&mut self, cutoff: u64) -> Option<SharedImmediate> {
        let index = self
            .shared
            .immediates
            .iter()
            .position(|immediate| immediate.owner.is_host() && immediate.id <= cutoff)?;
        self.shared.immediates.remove(index)
    }

    /// Whether an immediate other than a worker poll is pending: the loop runs it without waiting.
    pub fn has_runnable_shared_immediates(&self) -> bool {
        self.shared
            .immediates
            .iter()
            .any(|immediate| immediate.owner != SharedImmediateOwner::Worker)
    }

    /// Whether a worker poll is pending: a polled source the loop's wait stays bounded for.
    pub fn has_shared_worker_polls(&self) -> bool {
        self.shared
            .immediates
            .iter()
            .any(|immediate| immediate.owner == SharedImmediateOwner::Worker)
    }

    pub fn take_all_shared_immediates(&mut self) -> Vec<SharedImmediate> {
        std::mem::take(&mut self.shared.immediates).into()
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
        self.shared.immediate_ref.latch == ImmediateLatch::Held
            || self
                .shared
                .immediates
                .iter()
                .any(|immediate| immediate.owner.is_host())
    }

    pub fn discard_unreferenced_shared_immediates(&mut self) -> Vec<SharedCallback> {
        let mut retained = VecDeque::new();
        let mut released = Vec::new();
        for immediate in std::mem::take(&mut self.shared.immediates) {
            if immediate.owner.is_host() {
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
        matches!(self.shared.exit_phase, ExitPhase::Exiting(_))
    }

    /// The single Running -> Exiting(origin) transition; false when the exit already began.
    pub fn begin_shared_exit(&mut self, origin: ExitEventOrigin) -> bool {
        if self.shared_is_exiting() {
            return false;
        }
        self.shared.exit_phase = ExitPhase::Exiting(origin);
        true
    }

    pub fn reset_shared(&mut self) {
        self.shared = SharedCallbacks::default();
    }

    pub(crate) fn reset_cached_vm_roots(&mut self) {
        self.shared.next_ticks.clear();
        self.shared.immediates.clear();
        self.shared.queued_timers.clear();
        self.shared.timer_states.clear();
        self.shared.firing_timer_ids.clear();
        self.shared.refed_queued_timers = 0;
        self.shared.immediate_ref = ImmediateRefState::default();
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
            next_immediate_id: _,
            immediate_ref,
            queued_timers: _,
            timer_states,
            firing_timer_ids: _,
            refed_queued_timers: _,
            next_timer_sequence: _,
            next_timer_id: _,
            exit_phase,
        } = &self.shared;
        next_ticks.is_empty()
            && immediates.is_empty()
            && immediate_ref.count == 0
            && immediate_ref.latch == ImmediateLatch::Released
            && timer_states.is_empty()
            && matches!(exit_phase, ExitPhase::Running)
    }
}
