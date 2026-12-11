//! Test262 timers: the `setTimeout` and `clearTimeout` host functions and the queue of
//! callbacks the runner drains after the script's jobs.

use std::time::{Duration, Instant};

use quench_runtime::{NativeContext, RootId, RootedError};

use super::{Test262RuntimeHost, TestTimer};

const TIMER_MIN_DELAY_MS: f64 = 1.0;
const TIMER_MAX_DELAY_MS: f64 = 2_147_483_647.0;

impl Test262RuntimeHost {
    pub(super) fn take_next_timer(&mut self) -> Option<TestTimer> {
        let (index, deadline) = self
            .timers
            .iter()
            .enumerate()
            .min_by_key(|(_, timer)| (timer.deadline, timer.id))
            .map(|(index, timer)| (index, timer.deadline))?;
        let delay = deadline.saturating_duration_since(Instant::now());
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        Some(self.timers.remove(index))
    }

    fn cancel_timer(&mut self, id: u64) -> Option<TestTimer> {
        let index = self.timers.iter().position(|timer| timer.id == id)?;
        Some(self.timers.remove(index))
    }

    pub(super) fn take_all_timers(&mut self) -> Vec<TestTimer> {
        std::mem::take(&mut self.timers)
    }
}

/// The delay a `setTimeout` call requests, in milliseconds, clamped to the host's range.
fn timer_delay_ms(
    context: &mut NativeContext<'_>,
    requested: Option<RootId>,
) -> Result<f64, RootedError> {
    let delay = requested
        .map(|value| context.to_number(value))
        .transpose()?
        .unwrap_or(0.0);
    Ok(if !delay.is_finite() || delay <= 0.0 {
        TIMER_MIN_DELAY_MS
    } else {
        delay.clamp(TIMER_MIN_DELAY_MS, TIMER_MAX_DELAY_MS)
    })
}

pub(super) fn set_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        let error = context.type_error_rooted("setTimeout callback is not callable")?;
        return Err(context.throw(error));
    };
    if !context.is_callable_rooted(callback)? {
        let error = context.type_error_rooted("setTimeout callback is not callable")?;
        return Err(context.throw(error));
    }
    let delay = timer_delay_ms(context, args.get(1).copied())?;
    let callback = context.retain(callback)?;
    let mut retained_args = Vec::with_capacity(args.len().saturating_sub(2));
    for arg in args.iter().skip(2).copied() {
        retained_args.push(context.retain(arg)?);
    }
    let host = context.host_as::<Test262RuntimeHost>();
    let id = host.next_timer_id;
    host.next_timer_id = id
        .checked_add(1)
        .ok_or_else(|| RootedError::host("Test262 timer identifier space exhausted"))?;
    host.timers.push(TestTimer {
        id,
        callback,
        args: retained_args,
        deadline: Instant::now() + Duration::from_secs_f64(delay / 1000.0),
    });
    Ok(context.number(id as f64))
}

pub(super) fn clear_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = args
        .first()
        .copied()
        .map(|value| context.to_number(value))
        .transpose()?;
    if let Some(id) = id.filter(|id| id.is_finite() && *id >= 0.0) {
        if let Some(timer) = context
            .host_as::<Test262RuntimeHost>()
            .cancel_timer(id as u64)
        {
            context.release_root(timer.callback);
            for arg in timer.args {
                context.release_root(arg);
            }
        }
    }
    Ok(context.undefined())
}
