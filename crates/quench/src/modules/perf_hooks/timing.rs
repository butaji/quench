//! `performance.nodeTiming` and the event loop utilization: the node timing entry, its
//! milestones and `toJSON()`/inspection, and `eventLoopUtilization`.
use super::*;
use crate::modules::event_target_shared_vm::{DataValue, Member, install_members};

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
    define_node_timing_members(c, timing)?;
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
    install_members(c, prototype, &PROTOTYPE_MEMBERS, Attrs::HIDDEN, &[])?;
    Ok(prototype)
}

/// `PerformanceNodeTiming.prototype`'s methods.
const PROTOTYPE_MEMBERS: [Member; 1] = [method(
    "toJSON",
    crate::host::shared_vm::marked_operation!("perfNodeTimingToJson"),
    0,
)];

/// The entry's own `name`, `entryType` and `startTime` data: enumerable and configurable,
/// not writable.
const FIELD_MEMBERS: [Member; 3] = [
    Member::Data(Key::Name("name"), DataValue::Text(NODE_TIMING_NAME)),
    Member::Data(Key::Name("entryType"), DataValue::Text(NODE_TIMING_NAME)),
    Member::Data(Key::Name("startTime"), DataValue::Number(0.0)),
];
const FIELD_ATTRS: Attrs = Attrs::of(&[Attr::Enumerable, Attr::Configurable]);

/// The entry's `duration`, milestone, `idleTime` and `uvMetricsInfo` getters. Each milestone
/// getter's data is its milestone's name.
const GETTER_MEMBERS: [Member; 9] = [
    getter(
        "duration",
        crate::host::shared_vm::marked_operation!("perfNodeTimingNow"),
        MethodData::Plain,
    ),
    getter(
        "nodeStart",
        crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
        MethodData::Text("nodeStart"),
    ),
    getter(
        "v8Start",
        crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
        MethodData::Text("v8Start"),
    ),
    getter(
        "environment",
        crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
        MethodData::Text("environment"),
    ),
    getter(
        "loopStart",
        crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
        MethodData::Text("loopStart"),
    ),
    getter(
        "loopExit",
        crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
        MethodData::Text("loopExit"),
    ),
    getter(
        "bootstrapComplete",
        crate::host::shared_vm::marked_operation!("perfNodeTimingMilestone"),
        MethodData::Text("bootstrapComplete"),
    ),
    getter(
        "idleTime",
        crate::host::shared_vm::marked_operation!("perfNodeTimingIdleTime"),
        MethodData::Plain,
    ),
    getter(
        "uvMetricsInfo",
        crate::host::shared_vm::marked_operation!("perfNodeTimingUvMetrics"),
        MethodData::Plain,
    ),
];

/// The entry's own fields, then its getters.
fn define_node_timing_members(c: &mut Context<'_>, timing: RootId) -> Result<(), RootedError> {
    install_members(c, timing, &FIELD_MEMBERS, FIELD_ATTRS, &[])?;
    install_members(c, timing, &GETTER_MEMBERS, Attrs::ENUMERABLE, &[])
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
