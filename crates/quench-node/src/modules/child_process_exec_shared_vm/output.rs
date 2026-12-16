//! execFile's output: stdout and stderr chunks counted against maxBuffer, the kill that a
//! limit or timeout triggers, and the collected output a completion reports.
use super::*;
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::ErrorClass;

/// A stdout or stderr chunk. Past maxBuffer only the part that fits is kept, and the child is
/// killed.
pub(super) fn chunk_event(
    context: &mut NativeContext<'_>,
    state: RootId,
    kind: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let stopped = get(context, state, "stopped")?;
    if context.truthy_rooted(stopped)? {
        return Ok(());
    }
    let chunks = get(context, state, kind)?;
    let length = chunk_length(context, state, kind, value)?;
    let count_name = format!("{kind}Length");
    let prior = get(context, state, &count_name)?;
    let prior = number_option(context, prior).unwrap_or(0.0);
    let length = number_option(context, length).unwrap_or(0.0);
    let total = prior + length;
    let count = context.number(total);
    set(context, state, &count_name, count)?;
    let limit = max_buffer(context, state)?;
    let chunk = if total > limit {
        let start = context.number(0.0);
        let end = context.number((limit - prior).max(0.0));
        call_method(context, value, "slice", &[start, end])?
    } else {
        value
    };
    call_method(context, chunks, "push", &[chunk])?;
    if total > limit {
        exceed_max_buffer(context, state, kind)?;
    }
    Ok(())
}

/// A chunk's length: its byte length when the stream has an encoding, its `length` otherwise.
fn chunk_length(
    context: &mut NativeContext<'_>,
    state: RootId,
    kind: &str,
    value: RootId,
) -> Result<RootId, RootedError> {
    let child = get(context, state, "child")?;
    let emitter = get(context, child, kind)?;
    let encoding = get(context, emitter, "readableEncoding")?;
    if context.truthy_rooted(encoding)? {
        let buffer = get(context, state, "Buffer")?;
        call_method(context, buffer, "byteLength", &[value, encoding])
    } else {
        get(context, value, "length")
    }
}

/// The maxBuffer limit, which is `Infinity` when unset.
fn max_buffer(context: &mut NativeContext<'_>, state: RootId) -> Result<f64, RootedError> {
    let limit = get(context, state, "maxBuffer")?;
    Ok(number_option(context, limit).unwrap_or_else(|| {
        if context
            .rooted_value(limit)
            .is_some_and(|value| value.is_undefined())
        {
            f64::INFINITY
        } else {
            0.0
        }
    }))
}

/// The maxBuffer error of a stream past its limit, which kills the child.
fn exceed_max_buffer(
    context: &mut NativeContext<'_>,
    state: RootId,
    kind: &str,
) -> Result<(), RootedError> {
    let error = plain_coded(
        context,
        ErrorClass::RangeError,
        crate::modules::codes::CHILD_PROCESS_STDIO_MAXBUFFER,
        &format!("{kind} maxBuffer length exceeded"),
    )?;
    set(context, state, "error", error)?;
    kill(context, state)
}

/// The stdout and stderr a completion reports: the collected chunks joined as text when the
/// stream has an encoding, or concatenated as a Buffer.
pub(super) fn collected_output(
    context: &mut NativeContext<'_>,
    state: RootId,
) -> Result<Vec<RootId>, RootedError> {
    let buffer = get(context, state, "Buffer")?;
    let child = get(context, state, "child")?;
    let streams = ["stdout", "stderr"];
    let mut output = Vec::with_capacity(streams.len());
    for stream in streams {
        let chunks = get(context, state, stream)?;
        // SDK merge policy short-circuits the configured encoding before
        // reading a live optional stream, which user spawn hooks may replace.
        let configured = get(context, state, "encoding")?;
        let encoding = if context.truthy_rooted(configured)? {
            configured
        } else {
            let emitter = get(context, child, stream)?;
            if is_nullish(context, emitter) {
                context.undefined()
            } else {
                get(context, emitter, "readableEncoding")?
            }
        };
        output.push(if context.truthy_rooted(encoding)? {
            let empty = context.string_rooted("");
            call_method(context, chunks, "join", &[empty])?
        } else {
            call_method(context, buffer, "concat", &[chunks])?
        });
    }
    Ok(output)
}

pub(super) fn kill(context: &mut NativeContext<'_>, state: RootId) -> Result<(), RootedError> {
    let stopped = context.boolean(true);
    set(context, state, "stopped", stopped)?;
    close_streams(context, state)?;
    let child = get(context, state, "child")?;
    let signal = get(context, state, "killSignal")?;
    if let Err(error) = call_method(context, child, "kill", &[signal]) {
        let exception = match error.exception {
            Some(exception) => exception,
            None => context.error_rooted(&error.error.to_string())?,
        };
        set(context, state, "error", exception)?;
        let close = context.string_rooted("close");
        let data = context.array_rooted(&[state, close])?;
        let finish = context.host_function_with_data(operation!("execFileEvent"), data)?;
        let undefined = context.undefined();
        context.call_rooted(finish, undefined, &[])?;
    }
    Ok(())
}

pub(super) fn close_streams(
    context: &mut NativeContext<'_>,
    state: RootId,
) -> Result<(), RootedError> {
    let child = get(context, state, "child")?;
    for stream in ["stdout", "stderr"] {
        let emitter = get(context, child, stream)?;
        if !is_nullish(context, emitter) {
            call_method(context, emitter, "destroy", &[])?;
        }
    }
    Ok(())
}
