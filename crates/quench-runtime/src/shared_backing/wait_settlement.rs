//! Waiter settlement: the enrollment width check, cancellation by termination, and the blocking wait.
use super::*;

pub(super) fn wait_width(width: usize) -> Result<(), AccessError> {
    if !matches!(width, 4 | 8) {
        return Err(AccessError::Width);
    }
    Ok(())
}

/// Wakes a blocked waiter as cancelled when the execution is terminated.
pub(super) fn register_cancellation(
    interrupt: &crate::ExecutionInterrupt,
    waiter: &Arc<Waiter>,
) -> Arc<dyn Fn() + Send + Sync> {
    let waiter = waiter.clone();
    let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let mut state = waiter.notified.lock().unwrap_or_else(|e| e.into_inner());
        state.settle(WaitState::Cancelled);
        waiter.wake.notify_one();
    });
    interrupt.register_termination_waker(&callback);
    callback
}

/// Blocks until the waiter is settled, or the deadline passes (`None`, then the caller withdraws).
pub(super) fn await_settlement(
    waiter: &Waiter,
    deadline: Option<Instant>,
) -> Result<Option<WaitResult>, AccessError> {
    let mut state = waiter.notified.lock().map_err(|_| AccessError::Poisoned)?;
    loop {
        match state.finished() {
            Some(WaitResult::Cancelled) => return Ok(None),
            Some(result) => return Ok(Some(result)),
            None => {}
        }
        match deadline {
            None => state = waiter.wake.wait(state).map_err(|_| AccessError::Poisoned)?,
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(crate::clock::host_instant());
                if remaining.is_zero() {
                    return Ok(None);
                }
                let (next, _) = waiter
                    .wake
                    .wait_timeout(state, remaining)
                    .map_err(|_| AccessError::Poisoned)?;
                state = next;
            }
        }
    }
}
