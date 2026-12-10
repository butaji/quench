//! Standard streams: the terminal facts, `process.stdout`/`stderr` streams, their writes and ends, and `process._rawDebug`.

use super::*;
use crate::{modules::js::node_state, modules::node_errors_shared_vm::throw_with_code};

/// Whether the stream's descriptor is a terminal, as `isTTY`. A build-time evaluation keeps
/// it lazy, as it keeps the process identity: whether a descriptor is a terminal is the
/// running process's, and its gate refuses the initializer.
pub(super) fn install_terminal(
    context: &mut NativeContext<'_>,
    stream: RootId,
    fd: i32,
) -> Result<(), RootedError> {
    if crate::aot::prefix::active() {
        let data = context.number(f64::from(fd));
        let initializer = context.host_function_with_data(
            crate::host::shared_vm::operation!("processStreamTerminal"),
            data,
        )?;
        return context.define_lazy_data_properties_rooted(stream, &["isTTY"], true, initializer);
    }
    let tty = context.boolean(crate::modules::tty_state::is_terminal_fd(fd));
    install(context, stream, "isTTY", tty)
}

/// `install_terminal`'s lazy initializer, whose data is the stream's descriptor.
pub(crate) fn initialize_terminal(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let fd = context
        .rooted_value(data)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("invalid process stream descriptor"))? as i32;
    let process = process_root(context)?;
    let key = context.string_rooted(if fd == STDERR_FD { "stderr" } else { "stdout" });
    let stream = context.get_property_rooted(process, key)?;
    let terminal = if crate::aot::prefix::armed() {
        crate::aot::prefix::answer(crate::aot::prefix::Question::Terminal(fd))
            .ok_or_else(|| crate::aot::prefix::stop(context))?
    } else {
        crate::modules::tty_state::is_terminal_fd(fd)
    };
    let tty = context.boolean(terminal);
    install(context, stream, "isTTY", tty)?;
    Ok(context.undefined())
}

pub(super) fn create_stream(
    context: &mut NativeContext<'_>,
    fd: i32,
) -> Result<RootId, RootedError> {
    let stream = context.object_rooted()?;
    let writable = context.boolean(true);
    install(context, stream, "writable", writable)?;
    install(context, stream, "_isStdio", writable)?;
    install_terminal(context, stream, fd)?;
    let fd_value = context.number(fd as f64);
    install(context, stream, "fd", fd_value)?;
    let data = context.number(fd as f64);
    let write = context.host_function_with_data(
        crate::host::shared_vm::operation!("processStreamWrite"),
        data,
    )?;
    install(context, stream, "write", write)?;
    // process.stdout/stderr are special Node streams: calling end() flushes
    // any final chunk, but it must not close the underlying process file
    // descriptor. Quench writes synchronously, so an end callback can run in
    // the next microtask after the final write has completed.
    let end = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("processStdioEnd"),
        "end",
        stream,
    )?;
    install(context, stream, "end", end)?;
    // Quench writes process stdio synchronously, so it has no native stream
    // handle whose reference state needs changing. Keep the Node stream API
    // shape available to callers which ref/unref stdio around IPC reads.
    let reference =
        context.host_function(crate::host::shared_vm::operation!("processStdioReference"))?;
    install(context, stream, "ref", reference)?;
    install(context, stream, "unref", reference)?;
    Ok(stream)
}

/// `process.stdout.end(chunk, encoding, callback)`: writes a final chunk through the
/// stream's own `write` and calls `callback` with the stream as `this` in a microtask; the
/// descriptor stays open.
pub(crate) fn stdio_end(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let stream = context.host_function_data()?;
    let first = args.first().copied();
    let second = args.get(1).copied();
    let (chunk, encoding, callback) = match (first, second) {
        (Some(chunk), _) if context.is_callable_rooted(chunk)? => (None, None, Some(chunk)),
        (chunk, Some(encoding)) if context.is_callable_rooted(encoding)? => {
            (chunk, None, Some(encoding))
        }
        (chunk, encoding) => (chunk, encoding, args.get(2).copied()),
    };
    if let Some(chunk) = chunk {
        write_end_chunk(context, stream, chunk, encoding)?;
    }
    if let Some(callback) = callback {
        queue_end_callback(context, stream, callback)?;
    }
    Ok(stream)
}

/// The final chunk of `end`, written through the stream's own `write`; nullish chunks are skipped.
fn write_end_chunk(
    context: &mut NativeContext<'_>,
    stream: RootId,
    chunk: RootId,
    encoding: Option<RootId>,
) -> Result<(), RootedError> {
    let present = context
        .rooted_value(chunk)
        .is_some_and(|value| !value.is_undefined() && !value.is_null());
    if !present {
        return Ok(());
    }
    let key = context.string_rooted("write");
    let write = context.get_property_rooted(stream, key)?;
    let encoding = match encoding {
        Some(encoding) => encoding,
        None => context.undefined(),
    };
    context.call_rooted(write, stream, &[chunk, encoding])?;
    Ok(())
}

/// Queues `stdio_end`'s callback as a microtask when it is callable.
fn queue_end_callback(
    context: &mut NativeContext<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if !context.is_callable_rooted(callback)? {
        return Ok(());
    }
    let pair = context.array_rooted(&[callback, stream])?;
    let call = context.host_function_with_data(
        crate::host::shared_vm::operation!("processStdioEndCallback"),
        pair,
    )?;
    context.queue_microtask_rooted(call, &[])?;
    Ok(())
}

/// Calls `stdio_end`'s callback with its stream as `this`.
pub(crate) fn stdio_end_callback(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let pair = context.host_function_data()?;
    let callback_key = context.string_rooted("0");
    let callback = context.get_property_rooted(pair, callback_key)?;
    let stream_key = context.string_rooted("1");
    let stream = context.get_property_rooted(pair, stream_key)?;
    context.call_rooted(callback, stream, &[])
}

/// `process.stdout.ref()`/`unref()`: stdio has no handle to reference, so both return `this`.
pub(crate) fn stdio_reference(
    _: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(receiver)
}

pub(crate) fn stream_write(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let fd = stream_write_descriptor(context)?;
    let Some(chunk) = args.first().copied() else {
        return invalid_stream_chunk(context);
    };
    let (encoding, callback) = write_options(context, args)?;
    let bytes = chunk_bytes(context, chunk, encoding)?;
    deliver_stream_bytes(context, fd, bytes)?;
    // Stdio writes complete synchronously; Writable reports that on the next tick.
    if let Some(callback) = callback {
        let undefined = context.undefined();
        let null = context.null();
        super::super::shared_event_loop::queue_next_tick(context, callback, undefined, &[null])?;
    }
    Ok(context.boolean(true))
}

/// The descriptor (stdout or stderr) a stream's write function was created for.
fn stream_write_descriptor(context: &mut NativeContext<'_>) -> Result<i32, RootedError> {
    let fd_root = context.host_function_data()?;
    let fd = context
        .rooted_value(fd_root)
        .and_then(|value| value.as_number())
        .filter(|fd| *fd == STDOUT_FD as f64 || *fd == STDERR_FD as f64)
        .ok_or_else(|| RootedError::host("invalid process stream descriptor"))? as i32;
    Ok(fd)
}

/// The argument position of `write`'s callback when an encoding is given.
const WRITE_CALLBACK_POSITION: usize = 2;

/// `Writable.write(chunk[, encoding][, callback])`: a callable second argument is the
/// callback; a falsy encoding selects the stream's default.
fn write_options(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(Option<RootId>, Option<RootId>), RootedError> {
    let (encoding, callback) = match args.get(1).copied() {
        Some(value) if context.is_callable_rooted(value)? => (None, Some(value)),
        encoding => (encoding, args.get(WRITE_CALLBACK_POSITION).copied()),
    };
    let encoding = match encoding {
        Some(value) if context.truthy_rooted(value)? => Some(value),
        _ => None,
    };
    let callback = match callback {
        Some(value) if context.is_callable_rooted(value)? => Some(value),
        _ => None,
    };
    Ok((encoding, callback))
}

/// The bytes of a write chunk: a string encoded with `encoding`, or the bytes of a view.
fn chunk_bytes(
    context: &mut NativeContext<'_>,
    chunk: RootId,
    encoding: Option<RootId>,
) -> Result<Vec<u8>, RootedError> {
    if context.string_text(chunk)?.is_some() {
        return crate::modules::buffer_shared_vm::encode_bytes(context, chunk, encoding);
    }
    if !context.has_builtin_brand_rooted(chunk, quench_runtime::BuiltinBrand::ArrayBufferView)? {
        return Err(
            super::super::util_shared_vm::argument_type_error_with_expected(
                context,
                chunk,
                "chunk",
                "of type string or an instance of Buffer, TypedArray, or DataView",
            )?,
        );
    }
    context
        .view_bytes_rooted(chunk)
        .ok_or_else(|| RootedError::host("process stream byte view unavailable"))
}

/// Routes stdio bytes to the active sink: a build-time prefix, a worker's parent, or the
/// process's own descriptor.
fn deliver_stream_bytes(
    context: &mut NativeContext<'_>,
    fd: i32,
    bytes: Vec<u8>,
) -> Result<(), RootedError> {
    let worker = node_state(context)
        .borrow()
        .messaging
        .context
        .as_ref()
        .map(|worker| worker.control.clone());
    if crate::aot::prefix::armed() {
        // A build-time evaluation keeps its output for the image to write (`aot::prefix`).
        crate::aot::prefix::record(fd, bytes);
    } else if let Some(control) = worker {
        // A worker's stdio reaches its parent's `worker.stdout`/`worker.stderr`.
        control.write_output(fd == STDERR_FD, bytes);
    } else if fd == STDERR_FD {
        std::io::stderr()
            .lock()
            .write_all(&bytes)
            .map_err(|error| RootedError::host(error.to_string()))?;
    } else {
        write_stdout(context, &bytes)?;
    }
    Ok(())
}

/// Stdout bytes go to the embedding sink when one is installed, else to the process's stdout.
fn write_stdout(context: &mut NativeContext<'_>, bytes: &[u8]) -> Result<(), RootedError> {
    let shared = node_state(context);
    let state = shared.borrow();
    let output = state.stdout_output.clone().or_else(|| state.output.clone());
    drop(state);
    if let Some(output) = output {
        // Preserve the embedding API's existing text-only sink contract.
        output(&String::from_utf8_lossy(bytes));
        return Ok(());
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(bytes)
        .and_then(|()| stdout.flush())
        .map_err(|error| RootedError::host(error.to_string()))
}

fn invalid_stream_chunk(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let error = context.type_error_rooted(
        "The \"chunk\" argument must be of type string or an instance of Buffer",
    )?;
    Err(throw_with_code(
        context,
        error,
        crate::modules::codes::INVALID_ARG_TYPE,
    ))
}

pub(crate) fn raw_debug(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let message = format_raw_debug(context, args)?;
    let mut stderr = std::io::stderr().lock();
    stderr
        .write_all(message.as_bytes())
        .and_then(|()| stderr.write_all(b"\n"))
        .map_err(|error| RootedError::host(error.to_string()))?;
    Ok(context.undefined())
}

fn format_raw_debug(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<String, RootedError> {
    let Some((&first, rest)) = args.split_first() else {
        return Ok(String::new());
    };
    let format = context.to_string(first)?;
    let mut output = String::with_capacity(format.len());
    let mut rest = rest.iter().copied();
    let mut chars = format.chars();
    while let Some(character) = chars.next() {
        if character != '%' {
            output.push(character);
            continue;
        }
        let Some(specifier) = chars.next() else {
            output.push('%');
            break;
        };
        if specifier == '%' {
            output.push('%');
            continue;
        }
        if !matches!(specifier, 's' | 'd' | 'i' | 'f' | 'j' | 'o' | 'O') {
            output.push('%');
            output.push(specifier);
            continue;
        }
        match rest.next() {
            Some(value) => output.push_str(&context.to_string(value)?),
            None => {
                output.push('%');
                output.push(specifier);
            }
        }
    }
    push_extra_arguments(context, &mut output, rest)?;
    Ok(output)
}

fn push_extra_arguments(
    context: &mut NativeContext<'_>,
    output: &mut String,
    rest: impl Iterator<Item = RootId>,
) -> Result<(), RootedError> {
    for value in rest {
        output.push(' ');
        output.push_str(&context.to_string(value)?);
    }
    Ok(())
}
