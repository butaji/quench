//! `performance.nodeTiming` and the event loop utilization: the node timing entry, its
//! milestones and `toJSON()`/inspection, and `eventLoopUtilization`.
use super::*;

/// `process.hrtime()` in milliseconds, as `eventLoopUtilization` reads it.
fn hrtime_ms(c: &mut Context<'_>) -> f64 {
    let control = node_state(c).borrow().process_control.clone();
    let ns = control.monotonic_now_ns().unwrap_or_default().trunc();
    let seconds = (ns / NANOS_PER_SECOND).trunc();
    seconds * MILLIS_PER_SECOND + (ns - seconds * NANOS_PER_SECOND) / NANOS_PER_MILLI
}

fn utilization_object(c: &mut Context<'_>, idle: f64, active: f64) -> Outcome {
    let idle_root = c.number(idle);
    let active_root = c.number(active);
    let utilization = c.number(active / (idle + active));
    plain_object(
        c,
        &[
            ("idle", idle_root),
            ("active", active_root),
            ("utilization", utilization),
        ],
    )
}

fn field_number(c: &mut Context<'_>, object: RootId, name: &str) -> Result<f64, RootedError> {
    let value = get(c, object, name)?;
    c.to_number(value)
}

/// `eventLoopUtilization(util1, util2)`: the loop's idle and active milliseconds since it
/// started, since `util1`, or between `util1` and `util2`.
pub(crate) fn event_loop_utilization(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let loop_start = crate::modules::performance_binding_shared_vm::milestone_ns(c, "loopStart")?
        / NANOS_PER_MILLI;
    if loop_start <= 0.0 {
        let zero = c.number(0.0);
        return plain_object(
            c,
            &[("idle", zero), ("active", zero), ("utilization", zero)],
        );
    }
    let idle_time = node_state(c).borrow().process_control.event_loop_idle_ms();
    let first = arg(c, args, 0);
    let second = arg(c, args, 1);
    if c.truthy_rooted(second)? {
        let idle = field_number(c, first, "idle")? - field_number(c, second, "idle")?;
        let active = field_number(c, first, "active")? - field_number(c, second, "active")?;
        return utilization_object(c, idle, active);
    }
    let active = hrtime_ms(c) - loop_start - idle_time;
    if !c.truthy_rooted(first)? {
        return utilization_object(c, idle_time, active);
    }
    let idle = idle_time - field_number(c, first, "idle")?;
    let active = active - field_number(c, first, "active")?;
    utilization_object(c, idle, active)
}

/// `performance.nodeTiming`: an entry named `node` whose milestones read the clock, its
/// class's prototype under `PerformanceEntry.prototype`.
pub(super) fn node_timing(c: &mut Context<'_>) -> Outcome {
    let prototype = node_timing_prototype(c)?;
    let timing = c.object_rooted()?;
    c.set_prototype_rooted(timing, prototype)?;
    define_node_timing_fields(c, timing)?;
    define_node_timing_getters(c, timing)?;
    Ok(timing)
}

/// `PerformanceNodeTiming.prototype`: its `inspect` and `toJSON`, under the entry prototype.
fn node_timing_prototype(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("perfNodeTimingConstructor"),
        "PerformanceNodeTiming",
    )?;
    let prototype = get(c, class, "prototype")?;
    let entry_prototype = api_member(c, api::ENTRY_PROTOTYPE)?;
    c.set_prototype_rooted(prototype, entry_prototype)?;
    define_inspect(
        c,
        prototype,
        crate::host::shared_vm::marked_operation!("perfNodeTimingInspect"),
    )?;
    define_methods(
        c,
        prototype,
        &[(
            "toJSON",
            crate::host::shared_vm::marked_operation!("perfNodeTimingToJson"),
            0.0,
        )],
        false,
    )?;
    Ok(prototype)
}

/// The entry's own `name`, `entryType` and `startTime` data.
fn define_node_timing_fields(c: &mut Context<'_>, timing: RootId) -> Result<(), RootedError> {
    let name = c.string_rooted(NODE_TIMING_NAME);
    let zero = c.number(0.0);
    for (field, value) in [("name", name), ("entryType", name), ("startTime", zero)] {
        c.define_named_data_property_rooted(timing, field, value, false, true, true)?;
    }
    Ok(())
}

/// The entry's `duration`, milestone, `idleTime` and `uvMetricsInfo` getters.
fn define_node_timing_getters(c: &mut Context<'_>, timing: RootId) -> Result<(), RootedError> {
    let undefined = c.undefined();
    define_getter(
        c,
        timing,
        "duration",
        crate::host::shared_vm::marked_operation!("perfNodeTimingNow"),
        undefined,
        true,
    )?;
    for milestone in NODE_TIMING_MILESTONES {
        let label = c.string_rooted(milestone);
        define_getter(
            c,
            timing,
            milestone,
            crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
            label,
            true,
        )?;
    }
    define_getter(
        c,
        timing,
        "idleTime",
        crate::host::shared_vm::marked_operation!("perfNodeTimingIdleTime"),
        undefined,
        true,
    )?;
    define_getter(
        c,
        timing,
        "uvMetricsInfo",
        crate::host::shared_vm::marked_operation!("perfNodeTimingUvMetrics"),
        undefined,
        true,
    )
}

pub(crate) fn node_timing_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(illegal_constructor(c))
}

pub(crate) fn node_timing_now(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let elapsed = elapsed_ms(c);
    Ok(c.number(elapsed))
}

pub(crate) fn node_timing_milestone(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let label = c.host_function_data()?;
    let label = c.to_string(label)?;
    let value = milestone_ms(c, &label)?;
    Ok(c.number(value))
}

pub(crate) fn node_timing_idle_time(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let idle = node_state(c).borrow().process_control.event_loop_idle_ms();
    Ok(c.number(idle))
}

pub(crate) fn node_timing_uv_metrics(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let iterations = node_state(c)
        .borrow()
        .process_control
        .event_loop_iterations() as f64;
    let loop_count = c.number(iterations);
    let waiting = c.number(0.0);
    plain_object(
        c,
        &[
            ("loopCount", loop_count),
            ("events", loop_count),
            ("eventsWaiting", waiting),
        ],
    )
}

fn node_timing_projection(c: &mut Context<'_>, receiver: RootId) -> Outcome {
    let name = c.string_rooted(NODE_TIMING_NAME);
    let mut fields = vec![("name", name), ("entryType", name)];
    for field in ["startTime", "duration"]
        .into_iter()
        .chain(NODE_TIMING_JSON)
    {
        fields.push((field, get(c, receiver, field)?));
    }
    plain_object(c, &fields)
}

pub(crate) fn node_timing_to_json(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    node_timing_projection(c, receiver)
}

pub(crate) fn node_timing_inspect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    inspect_as(c, receiver, args, "PerformanceNodeTiming", |c| {
        node_timing_projection(c, receiver)
    })
}
