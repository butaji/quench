//! Stdio streams of a child: the guest's close of a stream, the resume of the streams no guest
//! consumes, and the host reads that feed each pipe.
use super::*;

/// The host reader's chunk size, for pipes read off the loop.
#[cfg(not(unix))]
const PIPE_READ_CHUNK_BYTES: usize = 16 * 1024;

#[cfg(not(unix))]
pub(super) fn spawn_reader<R: Read + Send + 'static>(
    mut reader: R,
    sender: mpsc::Sender<crate::host::node_host::ChildProcessEvent>,
    stdout: bool,
) {
    std::thread::spawn(move || {
        let mut bytes = [0; PIPE_READ_CHUNK_BYTES];
        loop {
            match reader.read(&mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(length) => {
                    let event = if stdout {
                        crate::host::node_host::ChildProcessEvent::Stdout(bytes[..length].to_vec())
                    } else {
                        crate::host::node_host::ChildProcessEvent::Stderr(bytes[..length].to_vec())
                    };
                    if sender.send(event).is_err() {
                        return;
                    }
                }
            }
        }
        let event = if stdout {
            crate::host::node_host::ChildProcessEvent::StdoutEnd
        } else {
            crate::host::node_host::ChildProcessEvent::StderrEnd
        };
        let _ = sender.send(event);
    });
}

/// Guest stream destruction closes our end of a child pipe independently of
/// EOF: a shell descendant may still hold its writer after the shell exits.
pub(crate) fn stream_closed(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let id_key = context.string_rooted("0");
    let id = context.get_property_rooted(data, id_key)?;
    let id = context
        .rooted_value(id)
        .and_then(quench_runtime::Value::as_number)
        .ok_or_else(|| RootedError::host("child stream close has no process id"))?
        as u64;
    let kind_key = context.string_rooted("1");
    let kind = context.get_property_rooted(data, kind_key)?;
    let is_stdout = context.truthy_rooted(kind)?;
    let state = node_state(context);
    if let Some(process) = state.borrow_mut().child.processes.get_mut(&id) {
        if is_stdout {
            process.stdout_terminal = true;
            #[cfg(unix)]
            process.stdout_pipe.close();
        } else {
            process.stderr_terminal = true;
            #[cfg(unix)]
            process.stderr_pipe.close();
        }
    }
    Ok(context.undefined())
}

pub(crate) fn queue_stdio_flush(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = context.host_function(crate::host::shared_vm::operation!(
        "childProcessFlushStdioRun",
    ))?;
    let receiver = context.undefined();
    crate::modules::shared_event_loop::queue_next_tick(context, callback, receiver, args)?;
    Ok(context.undefined())
}

/// The streams of child `id` that a flush resumes: its stdout and stderr, unless the child
/// inherited the descriptor.
fn flushable_streams(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
) -> [Option<RootId>; 2] {
    let state = state.borrow();
    state
        .child
        .processes
        .get(&id)
        .map(|process| {
            #[cfg(unix)]
            let streams = [
                (!process.stdout_pipe.inherited())
                    .then_some(process.stdout)
                    .flatten(),
                (!process.stderr_pipe.inherited())
                    .then_some(process.stderr)
                    .flatten(),
            ];
            #[cfg(not(unix))]
            let streams = [process.stdout, process.stderr];
            streams
        })
        .unwrap_or([None, None])
}

pub(crate) fn flush_stdio(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_arg(context, args, 0)
        .ok_or_else(|| RootedError::host("child stdio flush has no id"))? as u64;
    let state = node_state(context);
    let streams = flushable_streams(&state, id);
    for stream in streams.into_iter().flatten() {
        if is_null_root(context, stream) {
            continue;
        }
        let key = context.string_rooted("resume");
        let resume = context.get_property_rooted(stream, key)?;
        context.call_rooted(resume, stream, &[])?;
    }
    Ok(context.undefined())
}

pub(crate) fn request_read(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    {
        let id = args
            .first()
            .and_then(|root| context.rooted_value(*root))
            .and_then(quench_runtime::Value::as_number)
            .ok_or_else(|| RootedError::host("child output read has no id"))?
            as u64;
        let stdout = args
            .get(1)
            .copied()
            .map(|root| context.truthy_rooted(root))
            .transpose()?
            .unwrap_or(false);
        let state = node_state(context);
        if let Some(process) = state.borrow_mut().child.processes.get_mut(&id) {
            if stdout {
                process.stdout_pipe.request();
            } else {
                process.stderr_pipe.request();
            }
        };
    }
    #[cfg(not(unix))]
    let _ = args;
    Ok(context.undefined())
}

pub(crate) fn request_extra_read(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    {
        let id = args
            .first()
            .and_then(|root| context.rooted_value(*root))
            .and_then(quench_runtime::Value::as_number)
            .ok_or_else(|| RootedError::host("child extra-stdio read has no id"))?
            as u64;
        let index = args
            .get(1)
            .and_then(|root| context.rooted_value(*root))
            .and_then(quench_runtime::Value::as_number)
            .ok_or_else(|| RootedError::host("child extra-stdio read has no index"))?
            as usize;
        if let Some(output) = node_state(context)
            .borrow_mut()
            .child
            .processes
            .get_mut(&id)
            .and_then(|process| extra_output(process, index))
        {
            output.request();
        }
    }
    #[cfg(not(unix))]
    let _ = args;
    Ok(context.undefined())
}
