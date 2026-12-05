//! `Performance`: the class and the `performance` object, its entry methods, the resource
//! buffer-full handler, and `performance.toJSON()`.
use super::timing::node_timing;
use super::*;

/// The class `Performance` with its web members, `timeOrigin`, the buffer-full handler
/// accessor, `nodeTiming` and the inspection hook, extending `EventTarget`.
pub(super) fn performance_class(c: &mut Context<'_>, global: RootId) -> Outcome {
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
    let event_target = intrinsic(c, global, "EventTarget")?;
    let class = class(
        c,
        "Performance",
        crate::host::shared_vm::marked_operation!("perfConstructor"),
        0.0,
        Some(event_target),
    )?;
    let prototype = get(c, class, "prototype")?;
    let (before, after) = PERFORMANCE_METHODS.split_at(MEMBERS_BEFORE_TIME_ORIGIN);
    define_methods(c, prototype, before, true)?;
    define_time_origin(c, prototype)?;
    define_methods(c, prototype, after, true)?;
    define_tag(c, prototype, "Performance")?;
    let (utilization, resource_and_timerify) =
        PERFORMANCE_EXTENSIONS.split_at(EXTENSIONS_BEFORE_NODE_TIMING);
    define_methods(c, prototype, utilization, false)?;
    let node_timing = node_timing(c)?;
    c.define_named_data_property_rooted(prototype, "nodeTiming", node_timing, true, false, true)?;
    define_methods(c, prototype, resource_and_timerify, false)?;
    define_buffer_full_handler(c, prototype)?;
    define_inspect(
        c,
        prototype,
        crate::host::shared_vm::marked_operation!("perfInspect"),
    )?;
    Ok(class)
}

/// `timeOrigin`: an enumerable getter without a setter.
fn define_time_origin(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let undefined = c.undefined();
    define_getter(
        c,
        prototype,
        "timeOrigin",
        crate::host::shared_vm::marked_operation!("perfTimeOrigin"),
        undefined,
        true,
    )
}

/// `onresourcetimingbufferfull`: an enumerable, configurable accessor pair.
fn define_buffer_full_handler(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let key = c.string_rooted(BUFFER_FULL_HANDLER);
    let getter = c.host_function_named(
        crate::host::shared_vm::operation!("perfGetBufferFullHandler"),
        &format!("get {BUFFER_FULL_HANDLER}"),
    )?;
    let setter = c.host_function_named(
        crate::host::shared_vm::operation!("perfSetBufferFullHandler"),
        &format!("set {BUFFER_FULL_HANDLER}"),
    )?;
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(setter),
        enumerable: Some(true),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(prototype, key, fields)?;
    Ok(())
}

/// `performance`: an EventTarget carrying the brand the methods check, a record holding its
/// event handler attribute.
pub(super) fn create_performance(c: &mut Context<'_>, class: RootId) -> Outcome {
    let performance = c.object_rooted()?;
    let prototype = get(c, class, "prototype")?;
    c.set_prototype_rooted(performance, prototype)?;
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
    let event_target = intrinsic(c, global, "EventTarget")?;
    let maximum = get(c, event_target, "defaultMaxListeners")?;
    crate::modules::event_target_shared_vm::initialize_target(c, performance, maximum)?;
    let state = c.null_object_rooted()?;
    attach_slot(c, performance, api::PERFORMANCE_SLOT, state)?;
    Ok(performance)
}

pub(crate) fn performance_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(illegal_constructor(c))
}

pub(super) fn brand(c: &mut Context<'_>, receiver: RootId) -> Result<(), RootedError> {
    receiver_slot(c, receiver, api::PERFORMANCE_SLOT, "Performance").map(drop)
}

/// A method's required argument: `ERR_MISSING_ARGS` naming it when there is none.
pub(super) fn required(c: &mut Context<'_>, args: &[RootId], name: &str) -> Outcome {
    match args.first() {
        Some(&value) => Ok(value),
        None => Err(missing_args(c, &[name])),
    }
}

/// An optional name: undefined, or `${name}`.
fn optional_text(c: &mut Context<'_>, value: RootId) -> Result<Option<String>, RootedError> {
    if is_undefined(c, value) {
        return Ok(None);
    }
    to_text(c, value).map(Some)
}

pub(crate) fn clear_marks(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    let name = arg(c, args, 0);
    let name = optional_text(c, name)?;
    crate::modules::perf_timeline::clear_mark_timings(c, name.as_deref())?;
    crate::modules::perf_timeline::clear_buffer(
        c,
        crate::modules::perf_timeline::Buffer::Mark,
        name.as_deref(),
    );
    Ok(c.undefined())
}

pub(crate) fn clear_measures(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    clear(
        c,
        receiver,
        args,
        crate::modules::perf_timeline::Buffer::Measure,
    )
}

pub(crate) fn clear_resource_timings(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    clear(
        c,
        receiver,
        args,
        crate::modules::perf_timeline::Buffer::Resource,
    )
}

fn clear(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    buffer: crate::modules::perf_timeline::Buffer,
) -> Outcome {
    brand(c, receiver)?;
    let name = arg(c, args, 0);
    let name = optional_text(c, name)?;
    crate::modules::perf_timeline::clear_buffer(c, buffer, name.as_deref());
    Ok(c.undefined())
}

pub(crate) fn get_entries(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    crate::modules::perf_timeline::buffered_entries(c, None, None)
}

pub(crate) fn get_entries_by_name(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    brand(c, receiver)?;
    let name = required(c, args, "name")?;
    let name = to_text(c, name)?;
    let kind = arg(c, args, 1);
    let kind = optional_text(c, kind)?;
    crate::modules::perf_timeline::buffered_entries(c, Some(&name), kind.as_deref())
}

pub(crate) fn get_entries_by_type(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    brand(c, receiver)?;
    let kind = required(c, args, "type")?;
    let kind = to_text(c, kind)?;
    crate::modules::perf_timeline::buffered_entries(c, None, Some(&kind))
}

pub(crate) fn mark(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    let name = required(c, args, "name")?;
    let options = arg(c, args, 1);
    crate::modules::perf_timeline::mark(c, name, options)
}

pub(crate) fn performance_now(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    let elapsed = elapsed_ms(c);
    Ok(c.number(elapsed))
}

/// `setResourceTimingBufferSize(maxSize)`: `maxSize` as a WebIDL `unsigned long`.
pub(crate) fn set_resource_timing_buffer_size(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    brand(c, receiver)?;
    let size = required(c, args, "maxSize")?;
    let size = c.to_number(size)?;
    // WebIDL `unsigned long`.
    crate::modules::perf_timeline::set_resource_limit(
        c,
        quench_runtime::units::to_uint32(size) as usize,
    );
    Ok(c.undefined())
}

pub(crate) fn time_origin(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    let micros =
        crate::modules::performance_binding_shared_vm::milestone_ns(c, "timeOriginTimestamp")?;
    Ok(c.number(micros / MICROS_PER_MILLI))
}

pub(crate) fn to_json(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    let node_timing = get(c, receiver, "nodeTiming")?;
    let time_origin = get(c, receiver, "timeOrigin")?;
    let utilization = call_method(c, receiver, "eventLoopUtilization", &[])?;
    plain_object(
        c,
        &[
            ("nodeTiming", node_timing),
            ("timeOrigin", time_origin),
            ("eventLoopUtilization", utilization),
        ],
    )
}

pub(crate) fn performance_inspect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    inspect_as(c, receiver, args, "Performance", |c| {
        let node_timing = get(c, receiver, "nodeTiming")?;
        let time_origin = get(c, receiver, "timeOrigin")?;
        plain_object(
            c,
            &[("nodeTiming", node_timing), ("timeOrigin", time_origin)],
        )
    })
}

pub(crate) fn get_buffer_full_handler(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Outcome {
    let state = receiver_slot(c, receiver, api::PERFORMANCE_SLOT, "Performance")?;
    crate::modules::event_target_shared_vm::event_handler(c, state, BUFFER_FULL_HANDLER)
}

pub(crate) fn set_buffer_full_handler(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let state = receiver_slot(c, receiver, api::PERFORMANCE_SLOT, "Performance")?;
    let value = arg(c, args, 0);
    crate::modules::event_target_shared_vm::set_event_handler(
        c,
        receiver,
        state,
        BUFFER_FULL_HANDLER,
        BUFFER_FULL_EVENT,
        value,
    )?;
    Ok(c.undefined())
}

pub(crate) fn mark_resource_timing(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    crate::modules::perf_timeline::mark_resource_timing(c, args)
}
