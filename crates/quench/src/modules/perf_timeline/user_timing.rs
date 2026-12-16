//! User timing: marks and measures, the start and end times a measure reads from them, and
//! the buffers they are kept in, with the leak warning past the buffer's warning size.
use super::entries::create_entry;
use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `getMark(name)`: a timestamp, a `nodeTiming` milestone, or the named mark's start.
fn mark_time(c: &mut Context<'_>, value: RootId) -> Result<Option<f64>, RootedError> {
    if is_undefined(c, value) {
        return Ok(None);
    }
    if let Some(time) = number_option(c, value) {
        if time < 0.0 {
            return Err(invalid_timestamp(c, value));
        }
        return Ok(Some(time));
    }
    let name = to_text(c, value)?;
    if READ_ONLY_MARKS.contains(&name.as_str()) {
        return milestone_ms(c, &name).map(Some);
    }
    if let Some(time) = timeline(c, |timeline| timeline.mark_times.get(&name).copied()) {
        return Ok(Some(time));
    }
    let message = c.string_rooted(&format!("The \"{name}\" performance mark has not been set"));
    let kind = c.string_rooted("SyntaxError");
    let error = crate::modules::dom_exception_shared_vm::create(c, message, kind)?;
    Err(c.throw(error))
}

fn invalid_timestamp(c: &mut Context<'_>, value: RootId) -> RootedError {
    let text = match c.to_string(value) {
        Ok(text) => text,
        Err(error) => return error,
    };
    throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::PERFORMANCE_INVALID_TIMESTAMP,
        &format!("{text} is not a valid timestamp"),
    )
}

fn invalid_name(c: &mut Context<'_>, name: &str) -> RootedError {
    let value = c.string_rooted(name);
    crate::modules::util_shared_vm::invalid_value(c, value, "name", "is invalid")
}

/// `detail != null ? structuredClone(detail) : null`.
fn cloned_detail(c: &mut Context<'_>, detail: RootId) -> Outcome {
    if is_nullish(c, detail) {
        return Ok(c.null());
    }
    c.structured_clone_rooted(detail, None)
}

/// `new PerformanceMark(name, options)`: a mark whose start the mark timings keep.
pub(crate) fn mark_constructor(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "PerformanceMark", None)?;
    let Some(&name) = args.first() else {
        return Err(missing_args(c, &["name"]));
    };
    let options = arg(c, args, 1);
    let fields = mark_fields(c, name, options)?;
    let record = c.record_rooted(false, &ENTRY_FIELDS, &fields)?;
    attach_slot(c, receiver, api::ENTRY_SLOT, record)?;
    Ok(c.undefined())
}

fn mark_fields(
    c: &mut Context<'_>,
    name: RootId,
    options: RootId,
) -> Result<[RootId; 5], RootedError> {
    let name = to_text(c, name)?;
    if READ_ONLY_MARKS.contains(&name.as_str()) {
        return Err(invalid_name(c, &name));
    }
    let present = !is_nullish(c, options);
    if present {
        validate_object(c, options, "options")?;
    }
    let start = if present {
        get(c, options, "startTime")?
    } else {
        c.undefined()
    };
    let start = if is_nullish(c, start) {
        crate::modules::perf_hooks::now(c, start, &[])?
    } else {
        start
    };
    let time = validate_number(c, start, "startTime")?;
    if time < 0.0 {
        return Err(invalid_timestamp(c, start));
    }
    timeline(c, |timeline| timeline.mark_times.insert(name.clone(), time));
    let detail = if present {
        get(c, options, "detail")?
    } else {
        c.undefined()
    };
    let detail = cloned_detail(c, detail)?;
    let name = c.string_rooted(&name);
    let entry_type = c.string_rooted("mark");
    let duration = c.number(0.0);
    Ok([name, entry_type, start, duration, detail])
}

/// `performance.mark(name, options)`: a mark, enqueued and buffered.
pub(in crate::modules) fn mark(c: &mut Context<'_>, name: RootId, options: RootId) -> Outcome {
    let options = if is_undefined(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    let fields = mark_fields(c, name, options)?;
    let entry = create_entry(c, api::MARK_PROTOTYPE, &ENTRY_FIELDS, &fields)?;
    enqueue(c, entry)?;
    buffer_user_timing(c, entry, Buffer::Mark)?;
    Ok(entry)
}

fn invalid_measure(c: &mut Context<'_>, message: &str) -> RootedError {
    throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::PERFORMANCE_MEASURE_INVALID_OPTIONS,
        message,
    )
}

/// The option reads `calculateStartDuration` makes from a measure's options.
struct MeasureOptions {
    start: RootId,
    end: RootId,
    duration: RootId,
    /// Whether the options name a start or an end, so they are measure options.
    valid: bool,
}

/// `calculateStartDuration(startOrMeasureOptions, endMark)`: the measure's start and
/// duration from marks, timestamps and options.
fn start_duration(
    c: &mut Context<'_>,
    start_or_options: RootId,
    end_mark: RootId,
) -> Result<(f64, f64), RootedError> {
    let options = measure_options(c, start_or_options, end_mark)?;
    let end_time = measure_end(c, end_mark, &options)?;
    let start_time = measure_start(c, start_or_options, &options, end_time)?;
    Ok((start_time, end_time - start_time))
}

/// Reads the measure options and checks the combinations they may not take.
fn measure_options(
    c: &mut Context<'_>,
    start_or_options: RootId,
    end_mark: RootId,
) -> Result<MeasureOptions, RootedError> {
    let undefined = c.undefined();
    let is_options = c.is_object_rooted(start_or_options)? && !is_nullish(c, start_or_options);
    let mut options = MeasureOptions {
        start: undefined,
        end: undefined,
        duration: undefined,
        valid: false,
    };
    if is_options {
        options.start = get(c, start_or_options, "start")?;
        options.end = get(c, start_or_options, "end")?;
        options.duration = get(c, start_or_options, "duration")?;
        options.valid = !is_undefined(c, options.start) || !is_undefined(c, options.end);
    }
    if options.valid {
        check_measure_options(c, end_mark, &options)?;
    }
    Ok(options)
}

/// `endMark` and the options may not both be given, nor all of `start`, `end` and `duration`.
fn check_measure_options(
    c: &mut Context<'_>,
    end_mark: RootId,
    options: &MeasureOptions,
) -> Result<(), RootedError> {
    ensure(!is_undefined(c, end_mark), || {
        invalid_measure(c, "endMark must not be specified")
    })?;
    if !is_undefined(c, options.start)
        && !is_undefined(c, options.end)
        && !is_undefined(c, options.duration)
    {
        return Err(invalid_measure(
            c,
            "Must not have options.start, options.end, and options.duration specified",
        ));
    }
    Ok(())
}

/// The measure's end: the end mark, `options.end`, `start + duration`, else now. NaN when a
/// named mark is not in the timeline.
fn measure_end(
    c: &mut Context<'_>,
    end_mark: RootId,
    options: &MeasureOptions,
) -> Result<f64, RootedError> {
    let end = if !is_undefined(c, end_mark) {
        mark_time(c, end_mark)?
    } else if options.valid && !is_undefined(c, options.end) {
        mark_time(c, options.end)?
    } else if options.valid && !is_undefined(c, options.start) && !is_undefined(c, options.duration)
    {
        let start = mark_time(c, options.start)?.unwrap_or(f64::NAN);
        Some(start + mark_time(c, options.duration)?.unwrap_or(f64::NAN))
    } else {
        Some(crate::modules::perf_hooks::elapsed_ms(c))
    };
    Ok(end.unwrap_or(f64::NAN))
}

/// The measure's start: the start mark or timestamp, `end - duration`, else zero.
fn measure_start(
    c: &mut Context<'_>,
    start_or_options: RootId,
    options: &MeasureOptions,
    end_time: f64,
) -> Result<f64, RootedError> {
    let start_time = if c.string_text(start_or_options)?.is_some() {
        mark_time(c, start_or_options)?.unwrap_or(f64::NAN)
    } else if options.valid && !is_undefined(c, options.start) {
        mark_time(c, options.start)?.unwrap_or(f64::NAN)
    } else if options.valid && !is_undefined(c, options.duration) {
        end_time - mark_time(c, options.duration)?.unwrap_or(f64::NAN)
    } else {
        0.0
    };
    Ok(start_time)
}

/// `performance.measure(name, startOrMeasureOptions, endMark)`: a measure, enqueued and
/// buffered.
pub(in crate::modules) fn measure(
    c: &mut Context<'_>,
    name: RootId,
    start_or_options: RootId,
    end_mark: RootId,
) -> Outcome {
    if c.string_text(name)?.is_none() {
        return Err(type_error_arg(c, name, "name", "string"));
    }
    let start_or_options = if is_undefined(c, start_or_options) {
        c.object_rooted()?
    } else {
        start_or_options
    };
    let (start, duration) = start_duration(c, start_or_options, end_mark)?;
    let detail = if is_nullish(c, start_or_options) {
        c.undefined()
    } else {
        get(c, start_or_options, "detail")?
    };
    let detail = cloned_detail(c, detail)?;
    let entry_type = c.string_rooted("measure");
    let start = c.number(start);
    let duration = c.number(duration);
    let entry = create_entry(
        c,
        api::MEASURE_PROTOTYPE,
        &ENTRY_FIELDS,
        &[name, entry_type, start, duration, detail],
    )?;
    enqueue(c, entry)?;
    buffer_user_timing(c, entry, Buffer::Measure)?;
    Ok(entry)
}

/// `bufferUserTiming`: the entry kept, with one warning per type past `BUFFER_WARN_SIZE`.
fn buffer_user_timing(
    c: &mut Context<'_>,
    entry: RootId,
    buffer: Buffer,
) -> Result<(), RootedError> {
    match push_user_timing(c, entry, buffer)? {
        Some(count) => leak_warning(c, buffer, count),
        None => Ok(()),
    }
}

/// Keeps `entry` in its buffer. The buffer's count when it first passes `BUFFER_WARN_SIZE`
/// for this type, which warns once per type.
fn push_user_timing(
    c: &mut Context<'_>,
    entry: RootId,
    buffer: Buffer,
) -> Result<Option<usize>, RootedError> {
    let retained = c.retain(entry)?;
    Ok(timeline(c, |timeline| {
        let entries = buffer.entries(timeline);
        entries.push(retained);
        let count = entries.len();
        let warn = count > BUFFER_WARN_SIZE
            && !timeline
                .warned
                .iter()
                .any(|kind| kind == buffer.entry_type());
        if warn {
            timeline.warned.push(buffer.entry_type().to_owned());
        }
        warn.then_some(count)
    }))
}

/// Emits `MaxPerformanceEntryBufferExceededWarning` for a buffer grown to `count` entries.
fn leak_warning(c: &mut Context<'_>, buffer: Buffer, count: usize) -> Result<(), RootedError> {
    let kind = buffer.entry_type();
    let message = format!(
        "Possible perf_hooks memory leak detected. {count} {kind} entries added to the global performance entry buffer. Use {} to clear the buffer.",
        buffer.clearer()
    );
    let warning = c.error_rooted(&message)?;
    let name = c.string_rooted("MaxPerformanceEntryBufferExceededWarning");
    put(c, warning, "name", name)?;
    let kind = c.string_rooted(kind);
    put(c, warning, "entryType", kind)?;
    let count = c.number(count as f64);
    put(c, warning, "count", count)?;
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    call_method(c, process, "emitWarning", &[warning])?;
    Ok(())
}

/// `clearMarkTimings(name)`: one mark name, or all.
pub(in crate::modules) fn clear_mark_timings(
    c: &mut Context<'_>,
    name: Option<&str>,
) -> Result<(), RootedError> {
    match name {
        Some(name) if READ_ONLY_MARKS.contains(&name) => Err(invalid_name(c, name)),
        Some(name) => {
            timeline(c, |timeline| timeline.mark_times.remove(name));
            Ok(())
        }
        None => {
            timeline(c, |timeline| timeline.mark_times.clear());
            Ok(())
        }
    }
}
