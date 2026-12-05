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
    backing: Arc<SharedBacking>,
    waiter: Arc<Waiter>,
    offset: usize,
    deadline: Option<Instant>,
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
            .is_some_and(|d| Instant::now() >= d)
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
impl SharedBacking {
    pub fn wait_async(
        self: &Arc<Self>,
        offset: usize,
        width: usize,
        expected: u64,
        timeout: Option<Duration>,
    ) -> Result<AsyncStart, AccessError> {
        let _order = memory_order();
        if !matches!(width, 4 | 8) {
            return Err(AccessError::Width);
        }
        let mut storage = self.lock();
        let old = self.load_locked(&storage, offset, width)?;
        let mask = u64::MAX >> ((8 - width) * 8);
        if old != (expected & mask) {
            return Ok(AsyncStart::Ready(WaitResult::NotEqual));
        }
        if timeout == Some(Duration::ZERO) {
            return Ok(AsyncStart::Ready(WaitResult::TimedOut));
        }
        let deadline = timeout.and_then(|d| Instant::now().checked_add(d));
        let waiter = Waiter::new(deadline);
        storage.enroll(offset, waiter.clone())?;
        Ok(AsyncStart::Pending(AsyncWait {
            backing: self.clone(),
            waiter,
            offset,
            deadline,
        }))
    }
}
