//! Standard streams: the terminal facts, `process.stdout`/`stderr` streams, their writes and ends, and `process._rawDebug`.

use super::*;
use crate::host::shared_vm::{marked_operation, operation};
use crate::modules::js::THIRD_ARGUMENT;
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::event_target_shared_vm::{Accessor, AccessorName, Attr, Attrs, Key, Member, MethodData, install_members};
use crate::modules::js::memo;
use crate::modules::keys::{STDERR, STDOUT};
use crate::{modules::js::node_state, modules::node_errors_shared_vm::throw_with_code};

/// Whether the stream's descriptor is a terminal, as `isTTY`.
pub(super) fn install_terminal(
    context: &mut NativeContext<'_>,
    stream: RootId,
    fd: i32,
) -> Result<(), RootedError> {
    let tty = context.boolean(crate::modules::tty_state::is_terminal_fd(fd));
    install(context, stream, "isTTY", tty)
}

/// `process.stdout` and `process.stderr`: getter-only accessors, as Node defines them, so a
/// script cannot replace a stream (only its `write`). Each stream is built on its first read.
pub(super) fn install_standard_streams(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let getters = [
        ("stdout", marked_operation!("processStdoutGet")),
        ("stderr", marked_operation!("processStderrGet")),
    ];
    let mut table = Vec::with_capacity(getters.len());
    for (name, getter) in getters {
        let key = Key::Rooted(context.string_rooted(name));
        table.push(Member::Accessor(Accessor {
            key,
            getter,
            setter: None,
            getter_data: MethodData::Plain,
            setter_data: MethodData::Plain,
            naming: AccessorName::Keyed,
        }));
    }
    let attrs = Attrs::of(&[Attr::Enumerable, Attr::Configurable]);
    install_members(context, process, &table, attrs, &[])
}

pub(crate) fn stdout_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    standard_stream(context, STDOUT_FD)
}

pub(crate) fn stderr_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    standard_stream(context, STDERR_FD)
}

/// The cached stream of descriptor `fd`, built as an EventEmitter of the SDK's prototype.
fn standard_stream(context: &mut NativeContext<'_>, fd: i32) -> Result<RootId, RootedError> {
    let key = if fd == STDOUT_FD { STDOUT } else { STDERR };
    memo(context, key, |context| {
        let global = context.global_root()?;
        let name = context.string_rooted("__nodeEventEmitter");
        let emitter = context.get_property_rooted(global, name)?;
        let name = context.string_rooted("prototype");
        let prototype = context.get_property_rooted(emitter, name)?;
        let stream = create_stream(context, fd)?;
        context.set_prototype_rooted(stream, prototype)?;
        Ok(stream)
    })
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
    let write = context.host_function_with_data(operation!("processStreamWrite"), data)?;
    install(context, stream, "write", write)?;
    // process.stdout/stderr are special Node streams: calling end() flushes
    // any final chunk, but it must not close the underlying process file
    // descriptor. Quench writes synchronously, so an end callback can run in
    // the next microtask after the final write has completed.
    let end =
        context.host_function_named_with_data(operation!("processStdioEnd"), "end", stream)?;
    install(context, stream, "end", end)?;
    // Quench writes process stdio synchronously, so it has no native stream
    // handle whose reference state needs changing. Keep the Node stream API
    // shape available to callers which ref/unref stdio around IPC reads.
    let reference = context.host_function(operation!("processStdioReference"))?;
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
        (chunk, encoding) => (chunk, encoding, args.get(THIRD_ARGUMENT).copied()),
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
    let call = context.host_function_with_data(operation!("processStdioEndCallback"), pair)?;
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
    deliver_stream_bytes(context, fd, &bytes)?;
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
    ensure_built(context.has_builtin_brand_rooted(chunk, quench_runtime::BuiltinBrand::ArrayBufferView)?,
        || {
            super::super::util_shared_vm::argument_type_error_with_expected(
                context,
                chunk,
                "chunk",
                "of type string or an instance of Buffer, TypedArray, or DataView",
            )},)?;
    context
        .view_bytes_rooted(chunk)
        .ok_or_else(|| RootedError::host("process stream byte view unavailable"))
}

/// Routes stdio bytes to the active sink: a worker's parent, or the process's own descriptor.
pub(crate) fn deliver_stream_bytes(
    context: &mut NativeContext<'_>,
    fd: i32,
    bytes: &[u8],
) -> Result<(), RootedError> {
    let worker = node_state(context)
        .borrow()
        .modules
        .messaging
        .context
        .as_ref()
        .map(|worker| worker.control.clone());
    if let Some(control) = worker {
        // A worker's stdio reaches its parent's `worker.stdout`/`worker.stderr`.
        control.write_output(fd == STDERR_FD, bytes.to_vec());
    } else if fd == STDERR_FD {
        std::io::stderr()
            .lock()
            .write_all(bytes)
            .map_err(|error| RootedError::host(error.to_string()))?;
    } else {
        write_stdout(context, bytes)?;
    }
    Ok(())
}

/// Stdout bytes go to the embedding sink when one is installed, else to the process's stdout.
fn write_stdout(context: &mut NativeContext<'_>, bytes: &[u8]) -> Result<(), RootedError> {
    let shared = node_state(context);
    write_scalar_stdout(&shared, bytes).map_err(|error| RootedError::host(error.to_string()))
}

/// The same stdout sink as normal console writes, available without a VM context.
pub(crate) fn write_scalar_stdout(
    shared: &std::rc::Rc<std::cell::RefCell<crate::host::node_host::SharedNodeState>>,
    bytes: &[u8],
) -> std::io::Result<()> {
    let output = {
        let state = shared.borrow();
        state.stdout_output.clone().or_else(|| state.output.clone())
    };
    write_scalar_stdout_with_sink(output, bytes)
}

/// Writes through the same sink as normal console output, or to process stdout when absent.
pub(crate) fn write_scalar_stdout_with_sink(
    output: Option<crate::host::node_host::NodeOutputSink>,
    bytes: &[u8],
) -> std::io::Result<()> {
    if let Some(output) = output {
        // Preserve the embedding API's existing text-only sink contract.
        output(&String::from_utf8_lossy(bytes));
        return Ok(());
    }
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(bytes).and_then(|()| stdout.flush())
}

fn invalid_stream_chunk(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let error = context.type_error_rooted(
        "The \"chunk\" argument must be of type string or an instance of Buffer",
    )?;
    Err(throw_with_code(
        context,
        error,
        crate::modules::codes::INVALID_ARG_TYPE.as_str(),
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
