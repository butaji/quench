//! The guest's writes to a child's input streams: stdin and the extra inputs, each answered
//! with whether the write completed or is queued behind its callback.
use super::*;

/// Argument positions of the write, end and destroy hooks past the child id.
const WRITE_CALLBACK_ARG: usize = 2;
const EXTRA_WRITE_BYTES_ARG: usize = 2;
const EXTRA_WRITE_CALLBACK_ARG: usize = 3;
const EXTRA_END_CALLBACK_ARG: usize = 2;
const DESTROY_CALLBACK_ARG: usize = 2;

pub(crate) fn write_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_arg(context, args, 0)
        .ok_or_else(|| RootedError::host("child process write has no id"))? as u64;
    let bytes = args
        .get(1)
        .and_then(|root| context.view_bytes_rooted(*root))
        .unwrap_or_default();
    let callback = args
        .get(WRITE_CALLBACK_ARG)
        .copied()
        .ok_or_else(|| RootedError::host("child stdin write callback missing"))?;
    let callback = context.retain(callback)?;
    let state = node_state(context);
    let result = state.borrow_mut().child_processes.get_mut(&id).map_or_else(
        || Err(std::io::Error::from_raw_os_error(libc::EPIPE)),
        |process| process.stdin.write(bytes, callback),
    );
    write_outcome(context, result, callback)
}

/// A child pipe write's answer to JavaScript: `false` while the write is queued (the callback
/// stays retained for its completion), `true` once written, or the write's error thrown.
fn write_outcome(
    context: &mut NativeContext<'_>,
    result: std::io::Result<bool>,
    callback: RootId,
) -> Result<RootId, RootedError> {
    match result {
        Ok(false) => Ok(context.boolean(false)),
        Ok(true) => {
            context.release_root(callback);
            Ok(context.boolean(true))
        }
        Err(error) => {
            context.release_root(callback);
            let error = crate::modules::child_process_input_shared_vm::write_error(
                context,
                error.raw_os_error().unwrap_or(libc::EIO),
            )?;
            Err(context.throw(error))
        }
    }
}

pub(crate) fn write_extra_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_arg(context, args, 0)
        .ok_or_else(|| RootedError::host("child extra-stdio write has no id"))? as u64;
    let index = number_arg(context, args, 1)
        .ok_or_else(|| RootedError::host("child extra-stdio write has no index"))?
        as usize;
    let bytes = args
        .get(EXTRA_WRITE_BYTES_ARG)
        .and_then(|root| context.view_bytes_rooted(*root))
        .unwrap_or_default();
    let callback = args
        .get(EXTRA_WRITE_CALLBACK_ARG)
        .copied()
        .ok_or_else(|| RootedError::host("child extra-stdio write callback missing"))?;
    let callback = context.retain(callback)?;
    #[cfg(unix)]
    let result = node_state(context)
        .borrow_mut()
        .child_processes
        .get_mut(&id)
        .and_then(|process| extra_input(process, index).map(|input| input.write(bytes, callback)))
        .unwrap_or_else(|| Err(std::io::Error::from_raw_os_error(libc::EPIPE)));
    #[cfg(not(unix))]
    let result: std::io::Result<bool> = {
        let _ = (id, index, bytes);
        Err(std::io::Error::from_raw_os_error(libc::EPIPE))
    };
    write_outcome(context, result, callback)
}

pub(crate) fn end_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = args
        .first()
        .and_then(|root| context.rooted_value(*root))
        .and_then(quench_runtime::Value::as_number)
        .ok_or_else(|| RootedError::host("child stdin end id missing"))? as u64;
    let callback = args
        .get(1)
        .copied()
        .ok_or_else(|| RootedError::host("child stdin final callback missing"))?;
    let callback = context.retain(callback)?;
    let state = node_state(context);
    let completed = state
        .borrow_mut()
        .child_processes
        .get_mut(&id)
        .is_none_or(|process| process.stdin.end(callback));
    if completed {
        context.release_root(callback);
    }
    Ok(context.boolean(completed))
}

pub(crate) fn end_extra_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_arg(context, args, 0)
        .ok_or_else(|| RootedError::host("child extra-stdio end id missing"))? as u64;
    let index = number_arg(context, args, 1)
        .ok_or_else(|| RootedError::host("child extra-stdio end index missing"))?
        as usize;
    let callback = args
        .get(EXTRA_END_CALLBACK_ARG)
        .copied()
        .ok_or_else(|| RootedError::host("child extra-stdio final callback missing"))?;
    let callback = context.retain(callback)?;
    #[cfg(unix)]
    let completed = node_state(context)
        .borrow_mut()
        .child_processes
        .get_mut(&id)
        .and_then(|process| extra_input(process, index).map(|input| input.end(callback)))
        .unwrap_or(true);
    #[cfg(not(unix))]
    let completed = {
        let _ = (id, index);
        true
    };
    if completed {
        context.release_root(callback);
    }
    Ok(context.boolean(completed))
}

pub(crate) fn destroy_input(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_arg(context, args, 0)
        .ok_or_else(|| RootedError::host("child stdin destroy id missing"))? as u64;
    if let Some(process) = node_state(context)
        .borrow_mut()
        .child_processes
        .get_mut(&id)
    {
        process.stdin.close();
    }
    let error = args.get(1).copied().unwrap_or_else(|| context.null());
    let callback = args
        .get(DESTROY_CALLBACK_ARG)
        .copied()
        .ok_or_else(|| RootedError::host("child stdin destroy callback missing"))?;
    let undefined = context.undefined();
    context.call_rooted(callback, undefined, &[error])?;
    Ok(undefined)
}
