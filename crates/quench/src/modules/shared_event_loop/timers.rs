//! The shared loop's timer table: reserving ids, ordering due timers, their ref state and
//! completing or cancelling them.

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
        callback: SharedCallback,
    ) {
        self.shared.timers.push_back(SharedTimer {
            id,
            due: quench_runtime::clock::instant_now() + delay,
            interval,
            refed: true,
            callback,
        });
    }

    pub fn take_due_shared_timer(&mut self, now: std::time::Instant) -> Option<SharedTimer> {
        let index = self
            .shared
            .timers
            .iter()
            .enumerate()
            .filter(|(_, timer)| timer.due <= now)
            .min_by_key(|(_, timer)| timer.due)
            .map(|(index, _)| index)?;
        let timer = self.shared.timers.remove(index)?;
        self.shared.firing_timers.insert(
            timer.id,
            SharedFiringTimer {
                refed: timer.refed,
                refreshed_due: None,
                repeat_started: None,
            },
        );
        Some(timer)
    }

    pub fn next_shared_timer_due(&self) -> Option<std::time::Instant> {
        self.shared.timers.iter().map(|timer| timer.due).min()
    }

    pub fn has_refed_shared_timers(&self) -> bool {
        self.shared.timers.iter().any(|timer| timer.refed)
            || self.shared.firing_timers.values().any(|timer| timer.refed)
    }

    pub fn discard_unreferenced_shared_timers(&mut self) -> Vec<SharedCallback> {
        let mut retained = VecDeque::new();
        let mut released = Vec::new();
        for timer in std::mem::take(&mut self.shared.timers) {
            if timer.refed {
                retained.push_back(timer);
            } else {
                released.push(timer.callback);
                self.shared.cancelled_timers.remove(&timer.id);
            }
        }
        self.shared.timers = retained;
        released
    }

    pub fn set_shared_timer_ref(&mut self, id: u64, refed: bool) {
        if let Some(timer) = self.shared.timers.iter_mut().find(|timer| timer.id == id) {
            timer.refed = refed;
            return;
        }
        if let Some(current) = self.shared.firing_timers.get_mut(&id) {
            current.refed = refed;
        }
    }

    pub fn begin_shared_timer_repeat(&mut self, id: u64) {
        if let Some(timer) = self.shared.firing_timers.get_mut(&id) {
            timer.repeat_started = Some(quench_runtime::clock::instant_now());
        }
    }

    /// Refresh the existing queue/firing owner; the caller creates a new owner
    /// only when the previous callback has completed and been released.
    pub fn refresh_shared_timer(&mut self, id: u64, delay: std::time::Duration) -> bool {
        let due = quench_runtime::clock::instant_now() + delay;
        if let Some(index) = self.shared.timers.iter().position(|timer| timer.id == id) {
            let mut timer = self
                .shared
                .timers
                .remove(index)
                .expect("located queued timer");
            timer.due = due;
            self.shared.timers.push_back(timer);
            self.shared.cancelled_timers.remove(&id);
            return true;
        }
        if let Some(timer) = self.shared.firing_timers.get_mut(&id) {
            timer.refreshed_due = Some(due);
            self.shared.cancelled_timers.remove(&id);
            return true;
        }
        false
    }

    pub fn cancel_shared_timer(&mut self, id: u64) -> Option<SharedCallback> {
        if self.shared.firing_timers.contains_key(&id) {
            self.shared.cancelled_timers.insert(id);
            return None;
        }
        let index = self.shared.timers.iter().position(|timer| timer.id == id)?;
        self.shared.timers.remove(index).map(|timer| timer.callback)
    }

    pub fn complete_shared_timer(
        &mut self,
        mut timer: SharedTimer,
        completed_at: std::time::Instant,
    ) -> Option<SharedCallback> {
        let firing = self.shared.firing_timers.remove(&timer.id);
        if let Some(firing) = &firing {
            timer.refed = firing.refed;
        }
        if self.shared.cancelled_timers.remove(&timer.id) {
            return Some(timer.callback);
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
        self.shared.timers.push_back(SharedTimer {
            id: timer.id,
            due: next_due,
            interval: timer.interval,
            refed: timer.refed,
            callback: timer.callback,
        });
        None
    }
}
