//! `timerify`: wrapping a function so each call or construction is timed as a `function`
//! entry and recorded in an optional histogram.
use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attr, Attrs, DataValue, Key, Member,
};
use crate::modules::util_shared_vm::validate_object;

/// `timerify(fn, options)`: `fn` wrapped to time each call or construction as a `function`
/// entry, recording the nanoseconds in `options.histogram` when given.
pub(crate) fn timerify(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let function = arg(c, args, 0);
    validate_function(c, function, "fn")?;
    let options = arg(c, args, 1);
    let options = if is_undefined(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    validate_object(c, options, "options")?;
    let histogram = get(c, options, "histogram")?;
    check_histogram(c, histogram)?;
    let data = c.record_rooted(false, &TIMERIFIED, &[function, histogram])?;
    let timerified = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("perfTimerified"),
        "",
        data,
    )?;
    mirror_identity(c, timerified, function)?;
    Ok(timerified)
}

/// `options.histogram`, when given, is a histogram or carries a callable `record`.
fn check_histogram(c: &mut Context<'_>, histogram: RootId) -> Result<(), RootedError> {
    if is_undefined(c, histogram) {
        return Ok(());
    }
    let record = if crate::modules::perf_histogram::is_histogram(c, histogram)? {
        get(c, histogram, "record")?
    } else {
        c.undefined()
    };
    if !c.is_callable_rooted(record)? {
        return Err(type_error_arg(
            c,
            histogram,
            "options.histogram",
            "RecordableHistogram",
        ));
    }
    Ok(())
}

/// The timerified function's `length`, and a `name` prefixed with `timerified `.
fn mirror_identity(
    c: &mut Context<'_>,
    timerified: RootId,
    function: RootId,
) -> Result<(), RootedError> {
    let length = get(c, function, "length")?;
    install_members(
        c,
        timerified,
        &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
        Attrs::of(&[Attr::Enumerable]),
        &[length],
    )?;
    let name = get(c, function, "name")?;
    let name = c.to_string(name)?;
    let name = c.string_rooted(&format!("timerified {name}"));
    install_members(
        c,
        timerified,
        &[Member::Data(Key::Name("name"), DataValue::Capture(0))],
        Attrs::of(&[Attr::Enumerable]),
        &[name],
    )?;
    Ok(())
}

pub(crate) fn timerified(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let function = get(c, data, "function")?;
    let constructing = c.new_target_rooted().is_some();
    let start = elapsed_ms(c);
    let result = if constructing {
        c.construct_rooted(function, function, args)?
    } else {
        c.call_rooted(function, receiver, args)?
    };
    let start = c.number(start);
    let arguments = c.array_rooted(args)?;
    let call = c.record_rooted(false, &TIMED_CALL, &[data, start, arguments])?;
    if !constructing && !is_nullish(c, result) {
        let finally = get(c, result, "finally")?;
        if c.is_callable_rooted(finally)? {
            let complete = c.host_function_named_with_data(
                crate::host::shared_vm::operation!("perfTimedComplete"),
                "bound processComplete",
                call,
            )?;
            return c.call_rooted(finally, result, &[complete]);
        }
    }
    complete_timed_call(c, call)?;
    Ok(result)
}

pub(crate) fn timed_complete(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let call = c.host_function_data()?;
    complete_timed_call(c, call)?;
    Ok(c.undefined())
}

/// `processComplete`: the duration recorded in the histogram and enqueued as an entry carrying
/// the call's arguments.
fn complete_timed_call(c: &mut Context<'_>, call: RootId) -> Result<(), RootedError> {
    let data = get(c, call, "timerified")?;
    let start = get(c, call, "start")?;
    let start = number_of(c, start).unwrap_or_default();
    let duration = elapsed_ms(c) - start;
    let histogram = get(c, data, "histogram")?;
    if !is_undefined(c, histogram) {
        let nanos = c.number((duration * NANOS_PER_MILLI).ceil());
        call_method(c, histogram, "record", &[nanos])?;
    }
    let function = get(c, data, "function")?;
    let name = get(c, function, "name")?;
    let arguments = get(c, call, "arguments")?;
    let entry =
        crate::modules::perf_timeline::node_entry(c, name, "function", start, duration, arguments)?;
    for (index, value) in c
        .array_like_values_rooted(arguments)?
        .into_iter()
        .enumerate()
    {
        let key = c.number(index as f64);
        c.set_property_rooted(entry, key, value, entry)?;
    }
    crate::modules::perf_timeline::enqueue(c, entry)
}
