//! `internalBinding('performance')`: the milestones, observer counts and loop metrics, and
//! the `perf_hooks` group's host state (its shared data and timeline).
use crate::modules::event_target_shared_vm::{Attrs, Attr, DataValue, Key, Member, install_members};
use super::perf_hooks::UNREACHED_MILESTONE;
use crate::host::NodeHost;
use crate::modules::js::{Context, functions, node_state};
use quench_runtime::units::NANOSECONDS_PER_SECOND_F64;
use quench_runtime::{RootId, RootedError, Runtime, Value};
include!("performance_constants.rs");
#[derive(Default)]
pub(crate) struct State {
    counts: Option<RootId>,
    milestones: Option<RootId>,
    uv_metrics: Option<RootId>,
    uv_metrics_bigint: Option<RootId>,
    /// The `perf_hooks` group's shared data (`perf_hooks::api`).
    pub(crate) api: Option<RootId>,
    pub(crate) timeline: super::perf_timeline::Timeline,
}
fn unsupported<T>(c: &mut Context<'_>, message: &str) -> Result<T, RootedError> {
    let error = c.error_rooted(message)?;
    super::node_errors_shared_vm::decorate_error(c, error, crate::modules::codes::NOT_IMPLEMENTED)?;
    Err(c.throw(error))
}
fn milestone(label: &str) -> usize {
    MILESTONES
        .iter()
        .find(|row| row.0 == label)
        .expect("SDK milestone owner")
        .1
}
fn entry(label: &str) -> Option<usize> {
    ENTRIES.iter().find(|row| row.0 == label).map(|row| row.1)
}
fn typed_array(c: &mut Context<'_>, name: &str, length: usize) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let key = c.string_rooted(name);
        let constructor = c.get_property_rooted(global, key)?;
        let length = c.number(length as f64);
        c.construct_rooted(constructor, constructor, &[length])
    })
}
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:performance", build)
}
/// The libuv metrics field of the events still waiting.
const UV_EVENTS_WAITING_FIELD: usize = 2;
/// The length of the libuv metrics buffers: the loop count, the events and the events waiting.
const UV_METRICS_FIELDS: usize = UV_EVENTS_WAITING_FIELD + 1;

fn build(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    define_constants(c, module)?;
    let counts = typed_array(c, "Uint32Array", ENTRIES.len())?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("observerCounts"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[counts],
    )?;
    let uv_metrics = define_uv_metrics(c, module)?;
    let milestones = milestone_buffer(c)?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("milestones"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[milestones],
    )?;
    retain_buffers(c, counts, milestones, uv_metrics)?;
    define_functions(c, module)?;
    Ok(module)
}

/// `constants`: the `performance` constants, as the table gives their enumerability.
fn define_constants(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let constants = c.object_rooted()?;
    for &(name, value, enumerable) in CONSTANTS {
        let key = c.string_rooted(name);
        let value = c.number(value as f64);
        let attrs = if enumerable {
            Attrs::of(&[Attr::Enumerable])
        } else {
            Attrs::of(&[])
        };
        install_members(
            c,
            constants,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            attrs,
            &[value],
        )?;
    }
    let key = c.string_rooted("constants");
    install_members(
        c,
        module,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[Attr::Enumerable]),
        &[constants],
    )?;
    Ok(())
}

/// Node's public libuv metrics buffers. They stay present even on runtimes without native
/// loop counters: their zero initialization matches the pre-event-loop snapshot and remains
/// safe for number and bigint readers. Returns the number and bigint buffers.
fn define_uv_metrics(c: &mut Context<'_>, module: RootId) -> Result<(RootId, RootId), RootedError> {
    let uv_metrics = typed_array(c, "Float64Array", UV_METRICS_FIELDS)?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("uvMetricsBuffer"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[uv_metrics],
    )?;
    let uv_metrics_bigint = typed_array(c, "BigUint64Array", UV_METRICS_FIELDS)?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("uvMetricsBigIntBuffer"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[uv_metrics_bigint],
    )?;
    Ok((uv_metrics, uv_metrics_bigint))
}

/// The milestone buffer: every milestone unknown (`-1`) until its time origin is set.
fn milestone_buffer(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let milestones = typed_array(c, "Float64Array", MILESTONES.len())?;
    for &(_, index) in MILESTONES {
        let key = c.string_rooted(&index.to_string());
        let unknown = c.number(UNREACHED_MILESTONE);
        c.set_property_rooted(milestones, key, unknown, milestones)?;
    }
    set_time_origins(c, milestones)?;
    Ok(milestones)
}

/// Retains the buffers the native side reads and writes, in the node state.
fn retain_buffers(
    c: &mut Context<'_>,
    counts: RootId,
    milestones: RootId,
    (uv_metrics, uv_metrics_bigint): (RootId, RootId),
) -> Result<(), RootedError> {
    let shared = node_state(c);
    let retained_counts = c.retain(counts)?;
    let retained_milestones = match c.retain(milestones) {
        Ok(root) => root,
        Err(error) => {
            c.release_root(retained_counts);
            return Err(error);
        }
    };
    let retained_uv_metrics = c.retain(uv_metrics)?;
    let retained_uv_metrics_bigint = c.retain(uv_metrics_bigint)?;
    let mut state = shared.borrow_mut();
    state.native.performance.counts = Some(retained_counts);
    state.native.performance.milestones = Some(retained_milestones);
    state.native.performance.uv_metrics = Some(retained_uv_metrics);
    state.native.performance.uv_metrics_bigint = Some(retained_uv_metrics_bigint);
    Ok(())
}

/// The native functions of the binding.
fn define_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    functions(
        c,
        module,
        &[
            (
                "uvMetricsInfo",
                crate::host::shared_vm::operation!("performanceUvMetricsInfo"),
            ),
            (
                "now",
                crate::host::shared_vm::operation!("performanceNativeNow"),
            ),
            (
                "loopIdleTime",
                crate::host::shared_vm::operation!("performanceLoopIdleTime"),
            ),
            (
                "updateGarbageCollectionTracking",
                crate::host::shared_vm::operation!("performanceGcTracking"),
            ),
            (
                "notify",
                crate::host::shared_vm::operation!("performanceNotify"),
            ),
            (
                "markBootstrapComplete",
                crate::host::shared_vm::operation!("performanceBootstrapMark"),
            ),
        ],
    )?;
    Ok(())
}

/// The gap Quench reports between successive start-up milestones before the event loop:
/// it measures no V8, environment or bootstrap phase of its own, so each follows the time
/// origin by one more millisecond, in Node's order.
const STARTUP_MILESTONE_GAP_NS: f64 = 1_000_000.0;
/// `environment`'s offset from the time origin: the second gap.
const ENVIRONMENT_MILESTONE_NS: f64 = 2.0 * STARTUP_MILESTONE_GAP_NS;
/// `bootstrapComplete`'s offset from the time origin: the third gap.
const BOOTSTRAP_COMPLETE_MILESTONE_NS: f64 = 3.0 * STARTUP_MILESTONE_GAP_NS;

/// The process's time origins in `milestones`: its own clocks' readings at its start.
fn set_time_origins(c: &mut Context<'_>, milestones: RootId) -> Result<(), RootedError> {
    let origins = node_state(c).borrow().process_control.performance_origins();
    let Some((monotonic_ns, unix_micros)) = origins else {
        return unsupported(
            c,
            "Performance time origin requires native monotonic and wall clocks",
        );
    };
    for (label, value) in [
        ("timeOrigin", monotonic_ns),
        ("timeOriginTimestamp", unix_micros),
        ("nodeStart", monotonic_ns),
        ("v8Start", monotonic_ns + STARTUP_MILESTONE_GAP_NS),
        ("environment", monotonic_ns + ENVIRONMENT_MILESTONE_NS),
        (
            "bootstrapComplete",
            monotonic_ns + BOOTSTRAP_COMPLETE_MILESTONE_NS,
        ),
    ] {
        let key = c.string_rooted(&milestone(label).to_string());
        let value = c.number(value);
        c.set_property_rooted(milestones, key, value, milestones)?;
    }
    Ok(())
}

/// Replaces a restored snapshot's time origins, the builder's, with this process's, as
/// Node's `refreshTimeOrigin` does after its own snapshot.
pub(crate) fn refresh_time_origins(c: &mut Context<'_>) -> Result<(), RootedError> {
    let milestones = node_state(c).borrow().native.performance.milestones;
    milestones.map_or(Ok(()), |milestones| set_time_origins(c, milestones))
}

pub(crate) fn now(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    {
        let undefined = c.undefined();
        super::perf_hooks::now(c, undefined, &[])
    }
}

pub(crate) fn uv_metrics_info(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = node_state(c);
    let (number_buffer, bigint_buffer, process_control) = {
        let shared = state.borrow();
        (
            shared.native.performance.uv_metrics,
            shared.native.performance.uv_metrics_bigint,
            shared.process_control.clone(),
        )
    };
    let number_buffer = number_buffer
        .ok_or_else(|| RootedError::host("libuv metrics buffer is not initialized"))?;
    let bigint_buffer = bigint_buffer
        .ok_or_else(|| RootedError::host("libuv bigint metrics buffer is not initialized"))?;
    let count = process_control.event_loop_iterations();
    for (index, value) in [(0, count), (1, count), (UV_EVENTS_WAITING_FIELD, 0)] {
        let key = c.string_rooted(&index.to_string());
        let number = c.number(value as f64);
        c.set_property_rooted(number_buffer, key, number, number_buffer)?;
        let key = c.string_rooted(&index.to_string());
        let bigint = c.bigint_rooted(value as i128);
        c.set_property_rooted(bigint_buffer, key, bigint, bigint_buffer)?;
    }
    Ok(c.undefined())
}

pub(crate) fn loop_idle_time(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    let control = shared.borrow().process_control.clone();
    let idle_ms = control.event_loop_idle_ms();
    Ok(c.number(idle_ms))
}
fn count(c: &mut Context<'_>, index: usize) -> Result<u32, RootedError> {
    let shared = node_state(c);
    let counts = shared
        .borrow()
        .native
        .performance
        .counts
        .ok_or_else(|| RootedError::host("Performance observer storage not initialized"))?;
    let key = c.string_rooted(&index.to_string());
    let value = c.get_property_rooted(counts, key)?;
    c.rooted_value(value)
        .and_then(Value::as_number)
        .map(|value| value as u32)
        .ok_or_else(|| RootedError::host("Performance observer storage is detached or unavailable"))
}
pub(crate) fn gc_tracking(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    // Quench currently has no runtime GC callback API. The exposed gc() path
    // reports a forced collection to observers after collection completes.
    Ok(c.undefined())
}

/// Report an explicit `global.gc()` call to `gc` observers. This is the narrow compatibility
/// path until runtime GC hooks exist.
pub(crate) fn notify_forced_gc(c: &mut Context<'_>, duration_ms: f64) -> Result<(), RootedError> {
    // Workers may expose global.gc() before Node's perf_hooks binding has
    // initialized the observer counters. With no counters there can be no GC
    // observer, so notification is a no-op.
    if node_state(c).borrow().native.performance.counts.is_none() {
        return Ok(());
    }
    if count(c, entry("gc").expect("SDK GC slot"))? == 0 {
        return Ok(());
    }
    let name = c.string_rooted("gc");
    let start_time = super::perf_hooks::elapsed_ms(c);
    let detail = c.object_rooted()?;
    for (field, constant) in [
        ("kind", "NODE_PERFORMANCE_GC_MAJOR"),
        ("flags", "NODE_PERFORMANCE_GC_FLAGS_FORCED"),
    ] {
        let value = c.number(f64::from(constant_value(constant)));
        let install_key = c.string_rooted(field);
        install_members(
            c,
            detail,
            &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    super::perf_timeline::observe_node_entry(
        c,
        name,
        "gc",
        start_time,
        duration_ms.max(0.0),
        detail,
    )
}

fn constant_value(name: &str) -> u32 {
    CONSTANTS
        .iter()
        .find(|row| row.0 == name)
        .expect("SDK performance constant")
        .1
}

/// The observer count of entry type `kind`, which host reporters read, moved by `delta`;
/// types the host does not report have none.
pub(crate) fn adjust_observer_count(
    c: &mut Context<'_>,
    kind: &str,
    delta: f64,
) -> Result<(), RootedError> {
    let (Some(index), Some(counts)) = (
        entry(kind),
        node_state(c).borrow().native.performance.counts,
    ) else {
        return Ok(());
    };
    let current = f64::from(count(c, index)?);
    let key = c.number(index as f64);
    let value = c.number(current + delta);
    c.set_property_rooted(counts, key, value, counts)?;
    Ok(())
}

/// Milestone `label`'s reading: nanoseconds, the time origin timestamp in microseconds, or
/// -1 when not reached.
pub(crate) fn milestone_ns(c: &mut Context<'_>, label: &str) -> Result<f64, RootedError> {
    binding(c)?;
    let milestones = node_state(c)
        .borrow()
        .native
        .performance
        .milestones
        .ok_or_else(|| RootedError::host("Performance milestones not initialized"))?;
    let key = c.number(milestone(label) as f64);
    let value = c.get_property_rooted(milestones, key)?;
    Ok(c.rooted_value(value)
        .and_then(Value::as_number)
        .unwrap_or(-1.0))
}
pub(crate) fn notify(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let type_root = args.first().copied().unwrap_or_else(|| c.undefined());
    let name = c.to_string(type_root)?;
    if let Some(index) = entry(&name) {
        if count(c, index)? > 0 {
            let value = args.get(1).copied().unwrap_or_else(|| c.undefined());
            super::perf_timeline::enqueue(c, value)?;
        }
    }
    Ok(c.undefined())
}
pub(crate) fn bootstrap_mark(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    let state = shared.borrow();
    let milestones = state
        .native
        .performance
        .milestones
        .ok_or_else(|| RootedError::host("Performance milestones not initialized"))?;
    let (monotonic, _) = state
        .process_control
        .performance_origins()
        .ok_or_else(|| RootedError::host("Monotonic time origin unavailable"))?;
    // Never earlier than the start-up milestone `set_time_origins` reported for it.
    let value = (monotonic + state.process_control.uptime() * NANOSECONDS_PER_SECOND_F64)
        .max(monotonic + BOOTSTRAP_COMPLETE_MILESTONE_NS);
    drop(state);
    let key = c.string_rooted(&milestone("bootstrapComplete").to_string());
    let value = c.number(value);
    c.set_property_rooted(milestones, key, value, milestones)?;
    Ok(c.undefined())
}
pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let state = std::mem::take(&mut shared.borrow_mut().native.performance);
    super::perf_timeline::release(runtime, state.timeline);
    for root in [
        state.counts,
        state.milestones,
        state.uv_metrics,
        state.uv_metrics_bigint,
        state.api,
    ]
    .into_iter()
    .flatten()
    {
        runtime.release_root(root);
    }
}

pub(crate) fn mark_loop_start(runtime: &mut Runtime<NodeHost>) -> Result<(), String> {
    let shared = runtime.host_mut().shared_state();
    let (control, milestones) = {
        let state = shared.borrow();
        (
            state.process_control.clone(),
            state.native.performance.milestones,
        )
    };
    control.start_event_loop();
    let (Some(start), Some(milestones)) = (control.loop_start_ns(), milestones) else {
        return Ok(());
    };
    let key = runtime.root(Value::number(milestone("loopStart") as f64));
    let value = runtime.root(Value::number(start));
    let result = runtime.set_property_rooted(milestones, key, value, milestones);
    runtime.release_root(key);
    runtime.release_root(value);
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err("Performance loopStart milestone is not writable".into()),
        Err(error) => Err(error.to_string()),
    }
}

pub(crate) fn mark_loop_exit(runtime: &mut Runtime<NodeHost>) -> Result<(), String> {
    let shared = runtime.host_mut().shared_state();
    let (control, milestones, origin) = {
        let state = shared.borrow();
        let Some((origin, _)) = state.process_control.performance_origins() else {
            return Ok(());
        };
        (
            state.process_control.clone(),
            state.native.performance.milestones,
            origin,
        )
    };
    let Some(milestones) = milestones else {
        return Ok(());
    };
    let value = control
        .monotonic_now_ns()
        .unwrap_or_else(|| origin + control.uptime() * NANOSECONDS_PER_SECOND_F64);
    let key = runtime.string_rooted(&milestone("loopExit").to_string());
    let value = runtime.root(Value::number(value));
    runtime
        .set_property_rooted(milestones, key, value, milestones)
        .map_err(|error| error.to_string())?;
    Ok(())
}

crate::host::startup_snapshot::snap_state!(State {
    counts,
    milestones,
    uv_metrics,
    uv_metrics_bigint,
    api,
    timeline
});
