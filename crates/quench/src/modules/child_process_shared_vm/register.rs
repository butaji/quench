//! Registration of a spawned child: its stdio streams and native handle are retained on the
//! child's process record, and its stream closes and IPC channel are wired to the loop.
use super::*;

/// Argument positions of the child, its stdout, its stderr and its stdin.
const CHILD_ARG: usize = 1;
const STDOUT_ARG: usize = 2;
const STDERR_ARG: usize = 3;
const STDIN_ARG: usize = 4;

/// The roots one registration retains on its process record.
struct Registration {
    child: RootId,
    stdin: RootId,
    stdout: RootId,
    stderr: RootId,
}

fn registration_arg(args: &[RootId], index: usize, what: &str) -> Result<RootId, RootedError> {
    args.get(index)
        .copied()
        .ok_or_else(|| RootedError::host(format!("child process registration has no {what}")))
}

pub(crate) fn register_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_arg(context, args, 0)
        .ok_or_else(|| RootedError::host("child process registration has no id"))?
        as u64;
    let child = registration_arg(args, CHILD_ARG, "child")?;
    let stdout = registration_arg(args, STDOUT_ARG, "stdout")?;
    let stderr = registration_arg(args, STDERR_ARG, "stderr")?;
    let stdin = registration_arg(args, STDIN_ARG, "stdin")?;
    let registration = Registration {
        stdin: context.retain(stdin)?,
        child: context.retain(child)?,
        stdout: context.retain(stdout)?,
        stderr: context.retain(stderr)?,
    };
    let Some(mut process) = node_state(context).borrow_mut().child.processes.remove(&id) else {
        return Err(RootedError::host(
            "child process registration id is unknown",
        ));
    };
    process.stdin_stream = Some(registration.stdin);
    process.child = Some(registration.child);
    process.stdout = Some(registration.stdout);
    process.stderr = Some(registration.stderr);
    node_state(context)
        .borrow_mut()
        .child
        .processes
        .insert(id, process);
    install_process_handle(context, id, registration.child)?;
    crate::modules::child_process_ipc_shared_vm::install(context, id, registration.child)?;
    watch_stream_close(context, id, registration.stdout, true)?;
    watch_stream_close(context, id, registration.stderr, false)?;
    Ok(context.undefined())
}

/// Reports a stream's close to the child's `childProcessStreamClosed` hook, unless the stream
/// is absent.
fn watch_stream_close(
    context: &mut NativeContext<'_>,
    id: u64,
    stream: RootId,
    is_stdout: bool,
) -> Result<(), RootedError> {
    if is_null_root(context, stream) {
        return Ok(());
    }
    let id = context.number(id as f64);
    let is_stdout = context.boolean(is_stdout);
    let data = context.array_rooted(&[id, is_stdout])?;
    let closed = context.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessStreamClosed"),
        data,
    )?;
    let key = context.string_rooted("once");
    let once = context.get_property_rooted(stream, key)?;
    let event = context.string_rooted("close");
    context.call_rooted(once, stream, &[event, closed])?;
    Ok(())
}
