//! Resource entries: the `PerformanceResourceTiming` getters and `toJSON`, the resource
//! entry each fetch buffers, and the buffer's overflow when it is full.
use super::entries::{create_entry, entry_record};
use super::*;

fn resource_record(c: &mut Context<'_>, receiver: RootId) -> Outcome {
    entry_record(c, receiver, "PerformanceResourceTiming")
}

fn timing_info(c: &mut Context<'_>, receiver: RootId) -> Outcome {
    let record = resource_record(c, receiver)?;
    get(c, record, "timingInfo")
}

pub(crate) fn resource_name(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let record = resource_record(c, receiver)?;
    get(c, record, "name")
}

pub(crate) fn resource_start_time(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let timing = timing_info(c, receiver)?;
    get(c, timing, "startTime")
}

pub(crate) fn resource_duration(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let timing = timing_info(c, receiver)?;
    let end = get(c, timing, "endTime")?;
    let start = get(c, timing, "startTime")?;
    c.subtract_rooted(end, start)
}

/// A resource entry's own field, which the getter's data names.
pub(crate) fn resource_field(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let field = c.host_function_data()?;
    let field = c.to_string(field)?;
    let record = resource_record(c, receiver)?;
    get(c, record, &field)
}

/// A timing getter: the path its data names in the timing info, undefined past a nullish step.
pub(crate) fn resource_timing(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let path = c.host_function_data()?;
    let mut value = timing_info(c, receiver)?;
    for step in c.array_like_values_rooted(path)? {
        if is_nullish(c, value) {
            return Ok(c.undefined());
        }
        let step = c.to_string(step)?;
        value = get(c, value, &step)?;
    }
    Ok(value)
}

pub(crate) fn resource_transfer_size(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Outcome {
    let record = resource_record(c, receiver)?;
    let mode = get(c, record, "cacheMode")?;
    match c.string_text(mode)?.as_deref() {
        Some(CACHE_LOCAL) => return Ok(c.number(0.0)),
        Some(CACHE_VALIDATED) => return Ok(c.number(TRANSFER_OVERHEAD)),
        _ => {}
    }
    let timing = get(c, record, "timingInfo")?;
    let size = get(c, timing, "encodedBodySize")?;
    let overhead = c.number(TRANSFER_OVERHEAD);
    c.arithmetic_rooted(quench_runtime::NativeArithmetic::Add, size, overhead)
}

pub(crate) fn resource_to_json(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    resource_record(c, receiver)?;
    let json = c.object_rooted()?;
    for name in RESOURCE_JSON {
        let value = get(c, receiver, name)?;
        put(c, json, name, value)?;
    }
    Ok(json)
}

/// `markResourceTiming(timingInfo, requestedUrl, initiatorType, global, cacheMode,
/// bodyInfo, responseStatus, deliveryType = '')`: a resource entry, enqueued and buffered.
pub(in crate::modules) fn mark_resource_timing(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [
        timing,
        url,
        initiator,
        _global,
        cache_mode,
        _body,
        status,
        delivery,
    ] = std::array::from_fn(|index| arg(c, args, index));
    let delivery = if is_undefined(c, delivery) {
        c.string_rooted("")
    } else {
        delivery
    };
    let entry_type = c.string_rooted("resource");
    let start = get(c, timing, "startTime")?;
    let undefined = c.undefined();
    let fields = [
        url, entry_type, start, undefined, undefined, timing, initiator, cache_mode, delivery,
        status,
    ];
    let entry = create_entry(c, api::RESOURCE_PROTOTYPE, &RESOURCE_FIELDS, &fields)?;
    enqueue(c, entry)?;
    buffer_resource(c, entry)?;
    Ok(entry)
}

fn buffer_resource(c: &mut Context<'_>, entry: RootId) -> Result<(), RootedError> {
    let retained = c.retain(entry)?;
    let schedule = timeline(c, |timeline| {
        if timeline.resources.len() < timeline.resource_limit && !timeline.overflow_pending {
            timeline.resources.push(retained);
            return false;
        }
        timeline.overflow.push(retained);
        !std::mem::replace(&mut timeline.overflow_pending, true)
    });
    if schedule {
        let callback =
            c.host_function(crate::host::shared_vm::operation!("perfResourceBufferFull"))?;
        let undefined = c.undefined();
        crate::modules::timers_shared_vm::set_immediate(c, undefined, &[callback])?;
    }
    Ok(())
}

/// The resource buffer's overflow: `resourcetimingbufferfull` dispatched while entries
/// remain over the limit, each round admitting what the limit then allows; a round that
/// admits none drops the rest.
pub(crate) fn resource_buffer_full(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    while timeline(c, |timeline| !timeline.overflow.is_empty()) {
        let performance = api_member(c, api::PERFORMANCE)?;
        let global = c.global_root()?;
        // A lazy global read by name: its initializer is linked with this read.
        let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
        let event = crate::modules::perf_hooks::intrinsic(c, global, "Event")?;
        let kind = c.string_rooted(crate::modules::perf_hooks::BUFFER_FULL_EVENT);
        let event = c.construct_rooted(event, event, &[kind])?;
        call_method(c, performance, "dispatchEvent", &[event])?;
        let dropped = timeline(c, |timeline| {
            let room = timeline
                .resource_limit
                .saturating_sub(timeline.resources.len())
                .min(timeline.overflow.len());
            let admitted = timeline.overflow.drain(..room).collect::<Vec<_>>();
            timeline.resources.extend(admitted);
            if room == 0 {
                std::mem::take(&mut timeline.overflow)
            } else {
                Vec::new()
            }
        });
        for root in dropped {
            c.release_root(root);
        }
    }
    timeline(c, |timeline| timeline.overflow_pending = false);
    Ok(c.undefined())
}

pub(in crate::modules) fn set_resource_limit(c: &mut Context<'_>, limit: usize) {
    timeline(c, |timeline| timeline.resource_limit = limit);
}
