//! The result object of a synchronous spawn: its error, status, signal, and output buffers, and
//! the encoded projection of those buffers.
use super::*;
use crate::modules::child_process_class_shared_vm::{STDERR, STDOUT};
use crate::modules::js::is_null;

pub(super) fn make_result(
    context: &mut NativeContext<'_>,
    pid: Option<u32>,
    status: Option<i32>,
    signal: Option<&str>,
    stdout: Option<&[u8]>,
    stderr: Option<&[u8]>,
    error: Option<(Option<i32>, &str, String)>,
) -> Result<RootId, RootedError> {
    let result = context.object_rooted()?;
    if let Some((errno, code, message)) = error {
        set_result_error(context, result, errno, code, &message)?;
    }
    let status = match status {
        Some(status) => context.number(status as f64),
        None => context.null(),
    };
    set_checked(context, result, "status", status, CHILD_RESULT_OWNER)?;
    let signal = match signal {
        Some(signal) => context.string_rooted(signal),
        None => context.null(),
    };
    set_checked(context, result, "signal", signal, CHILD_RESULT_OWNER)?;
    let (stdout, stderr, output) = result_buffers(context, pid.is_some(), stdout, stderr)?;
    set_checked(context, result, "output", output, CHILD_RESULT_OWNER)?;
    let pid = context.number(pid.unwrap_or(0) as f64);
    set_checked(context, result, "pid", pid, CHILD_RESULT_OWNER)?;
    set_checked(context, result, "stdout", stdout, CHILD_RESULT_OWNER)?;
    set_checked(context, result, "stderr", stderr, CHILD_RESULT_OWNER)?;
    Ok(result)
}

/// Sets the result's `error`: an error of `message` carrying its errno, when there is one, and
/// its `code`.
fn set_result_error(
    context: &mut NativeContext<'_>,
    result: RootId,
    errno: Option<i32>,
    code: &str,
    message: &str,
) -> Result<(), RootedError> {
    let value = context.error_rooted(message)?;
    if let Some(errno) = errno {
        let errno = context.number(-f64::from(errno));
        set_checked(context, value, "errno", errno, CHILD_RESULT_OWNER)?;
    }
    set_checked_string(context, value, "code", code, CHILD_RESULT_OWNER)?;
    set_checked(context, result, "error", value, CHILD_RESULT_OWNER)
}

/// The stdout, stderr and output-array roots of a result: buffers when the child was started,
/// else undefined, undefined and null.
fn result_buffers(
    context: &mut NativeContext<'_>,
    started: bool,
    stdout: Option<&[u8]>,
    stderr: Option<&[u8]>,
) -> Result<(RootId, RootId, RootId), RootedError> {
    if !started {
        let undefined = context.undefined();
        let null = context.null();
        return Ok((undefined, undefined, null));
    }
    let stdout = optional_buffer(context, stdout)?;
    let stderr = optional_buffer(context, stderr)?;
    let null = context.null();
    let output = context.array_rooted(&[null, stdout, stderr])?;
    Ok((stdout, stderr, output))
}

/// A buffer of the child's bytes, or null when the stream was not piped.
fn optional_buffer(
    context: &mut NativeContext<'_>,
    bytes: Option<&[u8]>,
) -> Result<RootId, RootedError> {
    match bytes {
        Some(bytes) => sync_buffer(context, bytes),
        None => Ok(context.null()),
    }
}

fn sync_buffer(context: &mut NativeContext<'_>, bytes: &[u8]) -> Result<RootId, RootedError> {
    let prototype = context.host_function_data()?;
    let buffer = context.uint8_array_rooted(bytes)?;
    context.set_prototype_rooted(buffer, prototype)?;
    Ok(buffer)
}

/// Projects the output buffers into strings when the options name an encoding other than
/// `buffer`.
pub(super) fn project_sync_output(
    context: &mut NativeContext<'_>,
    result: RootId,
    options: Option<RootId>,
) -> Result<(), RootedError> {
    let Some(options) = options else {
        return Ok(());
    };
    let encoding = property(context, options, "encoding")?;
    if !context.truthy_rooted(encoding)?
        || context.string_text(encoding)?.as_deref() == Some("buffer")
    {
        return Ok(());
    }
    let output = property(context, result, "output")?;
    if is_null(context, output) {
        return Ok(());
    }
    for (index, name) in [(STDOUT, "stdout"), (STDERR, "stderr")] {
        project_stream(context, result, output, encoding, index, name)?;
    }
    Ok(())
}

/// Replaces one buffer of the result, and its output entry, with its text in `encoding`.
fn project_stream(
    context: &mut NativeContext<'_>,
    result: RootId,
    output: RootId,
    encoding: RootId,
    index: usize,
    name: &str,
) -> Result<(), RootedError> {
    let buffer = property(context, result, name)?;
    if is_null(context, buffer) {
        return Ok(());
    }
    let to_string = property(context, buffer, "toString")?;
    let text = context.call_rooted(to_string, buffer, &[encoding])?;
    set_checked(context, result, name, text, CHILD_RESULT_OWNER)?;
    set_checked(
        context,
        output,
        &index.to_string(),
        text,
        CHILD_RESULT_OWNER,
    )
}
