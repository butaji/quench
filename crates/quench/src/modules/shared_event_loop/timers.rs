//! The shared loop's timers: reserving ids, the queue in firing order, each timer's lifecycle
//! (`TimerState`), its ref state, and completing or cancelling it. A timer's id finds its state
//! and its place, and ref'd queued timers are counted as they come and go, so no operation
//! scans the queue.

use super::*;

impl SharedEventLoop {
    pub fn reserve_shared_timer_id(&mut self) -> Option<u64> {
        let id = self.shared.next_timer_id;
        self.shared.next_timer_id = id.checked_add(1)?;
        Some(id)
    }

    pub fn queue_shared_timer(
        &mut self,
        id: u64,
        delay: std::time::Duration,
        interval: Option<std::time::Duration>,
        refed: bool,
        callback: SharedCallback,
    ) {
        self.push_timer(
            SharedTimer {
                id,
                due: quench_runtime::clock::instant_now() + delay,
                interval,
                callback,
            },
            RefState::from(refed),
        );
    }

    /// The first timer in firing order when it is due by `now`; it is firing from here on.
    pub fn take_due_shared_timer(&mut self, now: std::time::Instant) -> Option<SharedTimer> {
        let (&(due, _), _) = self.shared.queued_timers.first_key_value()?;
        if due > now {
            return None;
        }
        let (_, timer) = self.shared.queued_timers.pop_first()?;
        let refed = self.queued_refed(timer.id);
        self.shared.refed_queued_timers -= usize::from(refed.has_ref());
        let firing = SharedFiringTimer {
            refed,
            refreshed_due: None,
            repeat_started: None,
            cancelled: false,
        };
        self.shared.timer_states.insert(timer.id, TimerState::Firing(firing));
        self.shared.firing_timer_ids.push(timer.id);
        Some(timer)
    }

    pub fn next_shared_timer_due(&self) -> Option<std::time::Instant> {
        self.shared.queued_timers.first_key_value().map(|(&(due, _), _)| due)
    }

    pub fn has_refed_shared_timers(&self) -> bool {
        self.shared.refed_queued_timers != 0
            || self.firing_timers().any(|timer| timer.refed.has_ref())
    }

    pub fn discard_unreferenced_shared_timers(&mut self) -> Vec<SharedCallback> {
        let (refed, unrefed): (BTreeMap<_, _>, BTreeMap<_, _>) =
            std::mem::take(&mut self.shared.queued_timers)
                .into_iter()
                .partition(|(_, timer)| self.queued_refed(timer.id).has_ref());
        self.shared.queued_timers = refed;
        unrefed
            .into_values()
            .map(|timer| {
                self.shared.timer_states.remove(&timer.id);
                timer.callback
            })
            .collect()
    }

    /// Follows a handle's ref change. A timer that is neither queued nor firing has no state.
    pub fn set_shared_timer_ref(&mut self, id: u64, refed: bool) {
        let next = RefState::from(refed);
        match self.shared.timer_states.get_mut(&id) {
            Some(TimerState::Queued {
                refed: current, ..
            }) => {
                self.shared.refed_queued_timers = self.shared.refed_queued_timers
                    - usize::from(current.has_ref())
                    + usize::from(refed);
                *current = next;
            }
            Some(TimerState::Firing(firing)) => firing.refed = next,
            None => {}
        }
    }

    pub fn begin_shared_timer_repeat(&mut self, id: u64) {
        if let Some(TimerState::Firing(firing)) = self.shared.timer_states.get_mut(&id) {
            firing.repeat_started = Some(quench_runtime::clock::instant_now());
        }
    }

    /// Refresh the existing queue/firing owner; the caller creates a new owner
    /// only when the previous callback has completed and been released.
    pub fn refresh_shared_timer(&mut self, id: u64, delay: std::time::Duration) -> bool {
        let due = quench_runtime::clock::instant_now() + delay;
        if let Some(TimerState::Firing(firing)) = self.shared.timer_states.get_mut(&id) {
            firing.refreshed_due = Some(due);
            firing.cancelled = false;
            return true;
        }
        let Some((mut timer, refed)) = self.unqueue_timer(id) else {
            return false;
        };
        timer.due = due;
        self.push_timer(timer, refed);
        true
    }

    pub fn cancel_shared_timer(&mut self, id: u64) -> Option<SharedCallback> {
        if let Some(TimerState::Firing(firing)) = self.shared.timer_states.get_mut(&id) {
            firing.cancelled = true;
            return None;
        }
        self.unqueue_timer(id).map(|(timer, _)| timer.callback)
    }

    /// Completes a firing timer. A timer without a firing state was cancelled, so it is
    /// released, not requeued.
    pub fn complete_shared_timer(
        &mut self,
        mut timer: SharedTimer,
        completed_at: std::time::Instant,
    ) -> Option<SharedCallback> {
        self.shared.firing_timer_ids.retain(|&firing| firing != timer.id);
        let Some(TimerState::Firing(firing)) = self.shared.timer_states.remove(&timer.id) else {
            return Some(timer.callback);
        };
        if firing.cancelled {
            return Some(timer.callback);
        }
        let next_due = match timer.interval {
            Some(interval) => firing
                .repeat_started
                .unwrap_or(completed_at)
                .checked_add(interval),
            None => firing.refreshed_due,
        };
        let Some(next_due) = next_due else {
            return Some(timer.callback);
        };
        timer.due = next_due;
        self.push_timer(timer, firing.refed);
        None
    }

    /// Queues `timer` with its ref state after every timer due no later than it.
    fn push_timer(&mut self, timer: SharedTimer, refed: RefState) {
        let place = (timer.due, self.shared.next_timer_sequence);
        self.shared.next_timer_sequence += 1;
        self.shared.refed_queued_timers += usize::from(refed.has_ref());
        self.shared
            .timer_states
            .insert(timer.id, TimerState::Queued { place, refed });
        self.shared.queued_timers.insert(place, timer);
    }

    /// The ref state of a queued timer, which its queue state holds.
    fn queued_refed(&self, id: u64) -> RefState {
        let Some(&TimerState::Queued { refed, .. }) = self.shared.timer_states.get(&id) else {
            unreachable!("a queued timer has a queued state");
        };
        refed
    }

    /// Takes the queued timer `id` out of the queue, and its state with it, with its ref state.
    fn unqueue_timer(&mut self, id: u64) -> Option<(SharedTimer, RefState)> {
        let Some(&TimerState::Queued { place, refed }) = self.shared.timer_states.get(&id) else {
            return None;
        };
        self.shared.timer_states.remove(&id);
        let timer = self.shared.queued_timers.remove(&place)?;
        self.shared.refed_queued_timers -= usize::from(refed.has_ref());
        Some((timer, refed))
    }

    /// The firing timers' states.
    pub(super) fn firing_timers(&self) -> impl Iterator<Item = &SharedFiringTimer> {
        self.shared.firing_timer_ids.iter().filter_map(|id| match self.shared.timer_states.get(id) {
            Some(TimerState::Firing(firing)) => Some(firing),
            _ => None,
        })
    }
}
