//! The asynchronous waits of a shared data block: the pending wait a `wait_async` returns, its poll,
//! and its withdrawal from the waiter queue when it is dropped.

use super::*;

#[derive(Debug)]
pub enum AsyncStart {
    Ready(WaitResult),
    Pending(AsyncWait),
}
#[derive(Debug)]
pub struct AsyncWait {
    pub(super) backing: Arc<SharedBacking>,
    pub(super) waiter: Arc<Waiter>,
    pub(super) offset: usize,
    pub(super) deadline: Option<Instant>,
}
impl AsyncWait {
    pub fn poll(&self) -> Option<WaitResult> {
        let mut storage = self.backing.lock();
        let state = self
            .waiter
            .notified
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let timed_out = self
            .deadline
            .is_some_and(|d| crate::clock::host_instant() >= d)
            .then_some(WaitResult::TimedOut);
        let result = state.finished().or(timed_out);
        if result.is_some() {
            storage.withdraw(self.offset, &self.waiter);
        }
        result
    }
}
impl Drop for AsyncWait {
    fn drop(&mut self) {
        let mut storage = self.backing.lock();
        storage.withdraw(self.offset, &self.waiter);
    }
}
