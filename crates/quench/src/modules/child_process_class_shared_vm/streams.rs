//! A child's stdio streams: its stdout, stderr and stdin, its extra duplex pipes, and the
//! stream events the host pushes onto them.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;
use crate::modules::js::WRITE_CALLBACK_ARG;

/// `chunk` as a Buffer over the same bytes.
fn as_buffer(c: &mut Context<'_>, view: RootId) -> Outcome {
    let global = c.global_root()?;
    let buffer = get(c, global, "Buffer")?;
    let store = get(c, view, "buffer")?;
    let offset = get(c, view, "byteOffset")?;
    let length = get(c, view, "byteLength")?;
    call_method(c, buffer, "from", &[store, offset, length])
}

fn stdio_stream(c: &mut Context<'_>, child: RootId, index: RootId) -> Outcome {
    let stdio = get(c, child, "stdio")?;
    if !c.truthy_rooted(stdio)? {
        return Ok(c.undefined());
    }
    let index = c.to_string(index)?;
    get(c, stdio, &index)
}

fn push(c: &mut Context<'_>, stream: RootId, chunk: RootId) -> Result<(), RootedError> {
    if c.truthy_rooted(stream)? {
        call_method(c, stream, "push", &[chunk])?;
    }
    Ok(())
}

/// A stream event from the host: a chunk for `stdout`, `stderr` or an extra pipe, or the end
/// of one. Any other kind is not a stream event.
pub(super) fn stream_event(
    c: &mut Context<'_>,
    this: RootId,
    kind: &str,
    value: RootId,
    value2: RootId,
) -> Done {
    match kind {
        "stdout" | "stderr" => {
            let stream = get(c, this, kind)?;
            push_chunk(c, stream, value)
        }
        "extraStdout" => {
            let stream = stdio_stream(c, this, value2)?;
            push_chunk(c, stream, value)
        }
        "stdoutEnd" | "stderrEnd" => {
            let stream = get(c, this, kind.trim_end_matches("End"))?;
            end_stream(c, stream)
        }
        "extraStdoutEnd" => {
            let stream = stdio_stream(c, this, value)?;
            end_stream(c, stream)
        }
        _ => Ok(()),
    }
}

/// Pushes `value`, as a Buffer over its bytes, into `stream` when the stream exists.
fn push_chunk(c: &mut Context<'_>, stream: RootId, value: RootId) -> Done {
    let chunk = as_buffer(c, value)?;
    push(c, stream, chunk)
}

/// Ends `stream` by pushing null into it.
fn end_stream(c: &mut Context<'_>, stream: RootId) -> Done {
    let null = c.null();
    push(c, stream, null)
}

/// The child's stdio streams: the outputs and input the host piped, and the extra pipes,
/// all in `stdio` order. Returns stdin, stdout and stderr.
pub(super) fn attach_streams(
    c: &mut Context<'_>,
    this: RootId,
    id: RootId,
    started: RootId,
) -> Result<[RootId; 3], RootedError> {
    let piped = piped_values(c, started)?;
    let null = c.null();
    let stdout = if is_piped(c, &piped, STDOUT)? {
        output(c, id, true)?
    } else {
        null
    };
    put(c, this, "stdout", stdout)?;
    let stderr = if is_piped(c, &piped, STDERR)? {
        output(c, id, false)?
    } else {
        null
    };
    put(c, this, "stderr", stderr)?;
    let stdin = if is_piped(c, &piped, STDIN)? {
        input(c, id)?
    } else {
        null
    };
    put(c, this, "stdin", stdin)?;
    let mut stdio = vec![stdin, stdout, stderr];
    for (index, flag) in piped.iter().copied().enumerate().skip(FIRST_EXTRA_STDIO) {
        stdio.push(if c.truthy_rooted(flag)? {
            extra(c, id, index)?
        } else {
            null
        });
    }
    let stdio = c.array_rooted(&stdio)?;
    put(c, this, "stdio", stdio)?;
    Ok([stdin, stdout, stderr])
}

/// The values of the host's `started.piped` list, one per stdio index.
fn piped_values(c: &mut Context<'_>, started: RootId) -> Result<Vec<RootId>, RootedError> {
    let piped = get(c, started, "piped")?;
    c.array_like_values_rooted(piped)
}

/// Whether the host piped stdio `index`: an index past the list is not piped.
fn is_piped(c: &mut Context<'_>, piped: &[RootId], index: usize) -> Result<bool, RootedError> {
    match piped.get(index) {
        Some(flag) => c.truthy_rooted(*flag),
        None => Ok(false),
    }
}

/// A readable child output that asks the host for data as it is read.
fn output(c: &mut Context<'_>, id: RootId, stdout: bool) -> Outcome {
    let readable = stream_class(c, "Readable")?;
    let options = c.object_rooted()?;
    let which = c.boolean(stdout);
    let read = closure(
        c,
        crate::host::shared_vm::operation!("childProcessOutputRead"),
        &[id, which],
    )?;
    put(c, options, "read", read)?;
    let stream = c.construct_rooted(readable, readable, &[options])?;
    let handle = c.object_rooted()?;
    let read_start =
        c.host_function_named(crate::host::shared_vm::operation!("streamNop"), "readStart")?;
    put(c, handle, "readStart", read_start)?;
    put(c, stream, "_handle", handle)?;
    let destroy = operation(
        c,
        crate::host::shared_vm::operation!("childProcessDestroyReceiver"),
    )?;
    let event = c.string_rooted("end");
    call_method(c, stream, "once", &[event, destroy])?;
    Ok(stream)
}

pub(crate) fn output_read(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let which = capture(c, 1)?;
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessRead"),
        &[id, which],
    )
}

pub(crate) fn destroy_receiver(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    call_method(c, this, "destroy", &[])
}

/// Complete a stream write or final through `callback` once the host has taken it.
fn complete(c: &mut Context<'_>, result: Result<RootId, RootedError>, callback: RootId) -> Outcome {
    let undefined = c.undefined();
    match super::super::stream_shared_vm::attempt(result)? {
        Ok(completed) => {
            if c.truthy_rooted(completed)? {
                c.call_rooted(callback, undefined, &[])?;
            }
        }
        Err(error) => {
            c.call_rooted(callback, undefined, &[error])?;
        }
    }
    Ok(undefined)
}

fn bytes_of(c: &mut Context<'_>, chunk: RootId) -> Outcome {
    if c.with_view_bytes_rooted(chunk, |_| ()).is_some() {
        return Ok(chunk);
    }
    let global = c.global_root()?;
    let buffer = get(c, global, "Buffer")?;
    call_method(c, buffer, "from", &[chunk])
}

/// The child's stdin: a writable-only stream into the host pipe.
fn input(c: &mut Context<'_>, id: RootId) -> Outcome {
    let writable = stream_class(c, "Writable")?;
    let options = c.object_rooted()?;
    for (name, operation) in [
        (
            "write",
            crate::host::shared_vm::operation!("childProcessInputWrite"),
        ),
        (
            "final",
            crate::host::shared_vm::operation!("childProcessInputFinal"),
        ),
        (
            "destroy",
            crate::host::shared_vm::operation!("childProcessInputDestroy"),
        ),
    ] {
        let function = closure(c, operation, &[id])?;
        put(c, options, name, function)?;
    }
    let stream = c.construct_rooted(writable, writable, &[options])?;
    let key = c.string_rooted("readable");
    let no = c.boolean(false);
    install_members(
        c,
        stream,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[no],
    )?;
    Ok(stream)
}

pub(crate) fn input_write(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, WRITE_CALLBACK_ARG));
    let bytes = bytes_of(c, chunk)?;
    let result = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessWrite"),
        &[id, bytes, callback],
    );
    complete(c, result, callback)
}

pub(crate) fn input_final(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let callback = arg(c, args, 0);
    let result = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessEnd"),
        &[id, callback],
    );
    complete(c, result, callback)
}

pub(crate) fn input_destroy(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessDestroyInput"),
        &[id, error, callback],
    )
}

/// An extra pipe (`stdio[3+]`): a duplex over the host pipe at `index`.
fn extra(c: &mut Context<'_>, id: RootId, index: usize) -> Outcome {
    let duplex = stream_class(c, "Duplex")?;
    let options = c.object_rooted()?;
    let index = c.number(index as f64);
    for (name, operation) in [
        (
            "read",
            crate::host::shared_vm::operation!("childProcessExtraRead"),
        ),
        (
            "write",
            crate::host::shared_vm::operation!("childProcessExtraWrite"),
        ),
        (
            "final",
            crate::host::shared_vm::operation!("childProcessExtraFinal"),
        ),
    ] {
        let function = closure(c, operation, &[id, index])?;
        put(c, options, name, function)?;
    }
    c.construct_rooted(duplex, duplex, &[options])
}

pub(crate) fn extra_read(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let index = capture(c, 1)?;
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessReadExtra"),
        &[id, index],
    )
}

pub(crate) fn extra_write(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let index = capture(c, 1)?;
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, WRITE_CALLBACK_ARG));
    let bytes = bytes_of(c, chunk)?;
    let result = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessWriteExtra"),
        &[id, index, bytes, callback],
    );
    complete(c, result, callback)
}

pub(crate) fn extra_final(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let id = capture(c, 0)?;
    let index = capture(c, 1)?;
    let callback = arg(c, args, 0);
    let result = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessEndExtra"),
        &[id, index, callback],
    );
    complete(c, result, callback)
}
