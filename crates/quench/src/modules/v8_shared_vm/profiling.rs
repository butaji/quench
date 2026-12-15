//! `node:v8` GC profiler: its lifecycle state and the profile it reports.

use super::put_number;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{get, is_undefined, put, Context};
use quench_runtime::{RootId, RootedError};

/// A GC profiler's lifecycle: it starts once and stops once.
mod profiler {
    pub(super) const INITIALIZED: f64 = 0.0;
    pub(super) const STARTED: f64 = 1.0;
    pub(super) const STOPPED: f64 = 2.0;
    pub(crate) use crate::modules::keys::STATE;
    pub(super) const START_TIME: &str = "startTime";
    /// The profile format `stop()` reports.
    pub(super) const VERSION: f64 = 1.0;
}

fn profiler_key(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0builtin:v8-gc-profiler", |c| {
        Ok(c.private_symbol_rooted(Some("GCProfiler state")))
    })
}

fn profiler_state(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    let key = profiler_key(c)?;
    let state = if c.is_object_rooted(receiver)? {
        c.get_property_rooted(receiver, key)?
    } else {
        c.undefined()
    };
    if is_undefined(c, state) {
        let error = c.type_error_rooted("Illegal invocation")?;
        return Err(c.throw(error));
    }
    Ok(state)
}

/// `new GCProfiler()`.
pub(crate) fn gc_profiler(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "GCProfiler", None)?;
    let key = profiler_key(c)?;
    let state = c.null_object_rooted()?;
    put_number(c, state, profiler::STATE, profiler::INITIALIZED)?;
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[state],
    )?;
    Ok(receiver)
}

fn now_milliseconds() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_millis() as f64)
}

/// `profiler.start()`: begins once.
pub(crate) fn gc_profiler_start(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = profiler_state(c, receiver)?;
    let current = get(c, state, profiler::STATE)?;
    if c.to_number(current)? == profiler::INITIALIZED {
        put_number(c, state, profiler::START_TIME, now_milliseconds())?;
        put_number(c, state, profiler::STATE, profiler::STARTED)?;
    }
    Ok(c.undefined())
}

/// `profiler.stop()`: the profile once started; Quench reports no collector events.
pub(crate) fn gc_profiler_stop(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = profiler_state(c, receiver)?;
    let current = get(c, state, profiler::STATE)?;
    if c.to_number(current)? != profiler::STARTED {
        return Ok(c.undefined());
    }
    put_number(c, state, profiler::STATE, profiler::STOPPED)?;
    let profile = c.object_rooted()?;
    put_number(c, profile, "version", profiler::VERSION)?;
    let start = get(c, state, profiler::START_TIME)?;
    put(c, profile, "startTime", start)?;
    let statistics = c.array_rooted(&[])?;
    put(c, profile, "statistics", statistics)?;
    put_number(c, profile, "endTime", now_milliseconds())?;
    Ok(profile)
}
