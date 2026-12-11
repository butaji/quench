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
        self.push_timer(SharedTimer {
            id,
            due: quench_runtime::clock::instant_now() + delay,
            interval,
            refed,
            callback,
        });
    }

    /// The first timer in firing order when it is due by `now`; it is firing from here on.
    pub fn take_due_shared_timer(&mut self, now: std::time::Instant) -> Option<SharedTimer> {
        let (&(due, _), _) = self.shared.queued_timers.first_key_value()?;
        if due > now {
            return None;
        }
        let (_, timer) = self.shared.queued_timers.pop_first()?;
        self.shared.refed_queued_timers -= usize::from(timer.refed);
        let firing = SharedFiringTimer {
            refed: timer.refed,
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
        self.shared.refed_queued_timers != 0 || self.firing_timers().any(|timer| timer.refed)
    }

    pub fn discard_unreferenced_shared_timers(&mut self) -> Vec<SharedCallback> {
        let (refed, unrefed): (BTreeMap<_, _>, BTreeMap<_, _>) =
            std::mem::take(&mut self.shared.queued_timers)
                .into_iter()
                .partition(|(_, timer)| timer.refed);
        self.shared.queued_timers = refed;
        unrefed
            .into_values()
            .map(|timer| {
                self.shared.timer_states.remove(&timer.id);
                timer.callback
            })
            .collect()
    }

    pub fn set_shared_timer_ref(&mut self, id: u64, refed: bool) {
        match self.shared.timer_states.get_mut(&id) {
            Some(TimerState::Queued(place)) => {
                let timer = self.shared.queued_timers.get_mut(place).expect("queued timer");
                self.shared.refed_queued_timers =
                    self.shared.refed_queued_timers - usize::from(timer.refed) + usize::from(refed);
                timer.refed = refed;
            }
            Some(TimerState::Firing(firing)) => firing.refed = refed,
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
        let Some(mut timer) = self.unqueue_timer(id) else {
            return false;
        };
        timer.due = due;
        self.push_timer(timer);
        true
    }

    pub fn cancel_shared_timer(&mut self, id: u64) -> Option<SharedCallback> {
        if let Some(TimerState::Firing(firing)) = self.shared.timer_states.get_mut(&id) {
            firing.cancelled = true;
            return None;
        }
        self.unqueue_timer(id).map(|timer| timer.callback)
    }

    pub fn complete_shared_timer(
        &mut self,
        mut timer: SharedTimer,
        completed_at: std::time::Instant,
    ) -> Option<SharedCallback> {
        self.shared.firing_timer_ids.retain(|&firing| firing != timer.id);
        let firing = match self.shared.timer_states.remove(&timer.id) {
            Some(TimerState::Firing(firing)) => Some(firing),
            _ => None,
        };
        if let Some(firing) = &firing {
            timer.refed = firing.refed;
            if firing.cancelled {
                return Some(timer.callback);
            }
        }
        let next_due = match timer.interval {
            Some(interval) => firing
                .as_ref()
                .and_then(|firing| firing.repeat_started)
                .unwrap_or(completed_at)
                .checked_add(interval),
            None => firing.and_then(|firing| firing.refreshed_due),
        };
        let Some(next_due) = next_due else {
            return Some(timer.callback);
        };
        timer.due = next_due;
        self.push_timer(timer);
        None
    }

    /// Queues `timer` after every timer due no later than it.
    fn push_timer(&mut self, timer: SharedTimer) {
        let place = (timer.due, self.shared.next_timer_sequence);
        self.shared.next_timer_sequence += 1;
        self.shared.refed_queued_timers += usize::from(timer.refed);
        self.shared.timer_states.insert(timer.id, TimerState::Queued(place));
        self.shared.queued_timers.insert(place, timer);
    }

    /// Takes the queued timer `id` out of the queue, and its state with it.
    fn unqueue_timer(&mut self, id: u64) -> Option<SharedTimer> {
        let Some(&TimerState::Queued(place)) = self.shared.timer_states.get(&id) else {
            return None;
        };
        self.shared.timer_states.remove(&id);
        let timer = self.shared.queued_timers.remove(&place)?;
        self.shared.refed_queued_timers -= usize::from(timer.refed);
        Some(timer)
    }

    /// The firing timers' states.
    pub(super) fn firing_timers(&self) -> impl Iterator<Item = &SharedFiringTimer> {
        self.shared.firing_timer_ids.iter().filter_map(|id| match self.shared.timer_states.get(id) {
            Some(TimerState::Firing(firing)) => Some(firing),
            _ => None,
        })
    }
}
