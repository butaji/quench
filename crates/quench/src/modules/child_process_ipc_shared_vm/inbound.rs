//! Inbound delivery: each poll takes what every channel progressed, settles its completed
//! writes and handles, queues its frames for `ipcDecode`, and reports a disconnect.
use super::flow::Frame;
use super::*;
use crate::host::NodeHost;
use crate::modules::shared_event_loop::SharedCallback;
use std::cell::RefCell;

/// The channels with a target to deliver to: each child's IPC and the process channel.
fn owner_targets(state: &SharedNodeState) -> Vec<(u64, RootId)> {
    let mut owners = state
        .child
        .processes
        .iter()
        .filter_map(|(id, child)| {
            child
                .ipc
                .as_ref()
                .and(child.child)
                .map(|target| (*id, target))
        })
        .collect::<Vec<_>>();
    if state.process.ipc.channel.is_some() {
        if let Some(process) = state.process.module {
            owners.push((PROCESS_OWNER, process));
        }
    }
    owners
}

pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    let state = runtime.host_mut().shared_state();
    let owners = owner_targets(&state.borrow());
    let mut progressed = false;
    for (owner, target) in owners {
        progressed |= poll_owner(runtime, program, &state, owner, target)?;
    }
    Ok(progressed)
}

/// Delivers one channel's progress: its handles, its completed writes, its frames, then its
/// disconnect. Returns whether anything happened.
fn poll_owner(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &RefCell<SharedNodeState>,
    owner: u64,
    target: RootId,
) -> Result<bool, String> {
    let (progress, serialization) = {
        let mut state = state.borrow_mut();
        let channel = channel(&mut state, owner).expect("IPC owner snapshot");
        (channel.progress(), channel.serialization)
    };
    let mut progressed =
        !progress.frames.is_empty() || !progress.callbacks.is_empty() || progress.disconnected;
    #[cfg(unix)]
    {
        progressed |= !progress.close_handles.is_empty();
        settle_closed_handles(runtime, program, state, progress.close_handles)?;
    }
    queue_callbacks(runtime, program, state, progress.callbacks)?;
    for frame in progress.frames {
        deliver_frame(runtime, program, state, target, serialization, frame)?;
    }
    if progress.disconnected {
        disconnect_target(runtime, program, target)?;
    }
    Ok(progressed)
}

/// Closes each transferred handle whose frame was sent on the next tick, and releases the
/// roots of the rest.
#[cfg(unix)]
fn settle_closed_handles(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &RefCell<SharedNodeState>,
    handles: Vec<(RootId, bool)>,
) -> Result<(), String> {
    for (handle, sent) in handles {
        if sent {
            let close = runtime
                .host_function(crate::host::shared_vm::operation!("ipcCloseHandle"))
                .map_err(|error| runtime.format_error(program, &error.error))?;
            let receiver = runtime.root(Value::UNDEFINED);
            state
                .borrow_mut()
                .scheduler
                .queue_shared_next_tick(SharedCallback {
                    execution: None,
                    callback: close,
                    receiver,
                    args: vec![handle],
                });
        } else {
            runtime.release_root(handle);
        }
    }
    Ok(())
}

/// Queues each completed write's callback on the next tick, with whether it failed.
fn queue_callbacks(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &RefCell<SharedNodeState>,
    callbacks: Vec<(RootId, bool)>,
) -> Result<(), String> {
    for (callback, failed) in callbacks {
        let receiver = runtime.root(Value::UNDEFINED);
        let failed = runtime.root(if failed { Value::TRUE } else { Value::FALSE });
        let complete = runtime
            .host_function(crate::host::shared_vm::operation!("ipcComplete"))
            .map_err(|error| runtime.format_error(program, &error.error))?;
        state
            .borrow_mut()
            .scheduler
            .queue_shared_next_tick(SharedCallback {
                execution: None,
                callback: complete,
                receiver,
                args: vec![callback, failed],
            });
    }
    Ok(())
}

/// Queues a received frame for `ipcDecode`. Its descriptor travels with it only when the
/// frame carries a handle; a descriptor without a handle mark is dropped, closing it.
fn deliver_frame(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &RefCell<SharedNodeState>,
    target: RootId,
    serialization: Serialization,
    mut frame: Frame,
) -> Result<(), String> {
    let carries_handle = carries_handle(serialization, &mut frame);
    let decode = runtime
        .host_function(crate::host::shared_vm::operation!("ipcDecode"))
        .map_err(|error| runtime.format_error(program, &error.error))?;
    let receiver = runtime.root(Value::UNDEFINED);
    let target = runtime.root(
        runtime
            .rooted_value(target)
            .ok_or("IPC message target missing")?,
    );
    let mut state = state.borrow_mut();
    state.process.ipc.received.push_back(ReceivedMessage {
        serialization,
        bytes: frame.bytes,
        carries_handle,
        #[cfg(unix)]
        descriptor: frame.descriptor.filter(|_| carries_handle),
    });
    state.scheduler.queue_shared_next_tick(SharedCallback {
        execution: None,
        callback: decode,
        receiver,
        args: vec![target],
    });
    Ok(())
}

/// Whether a frame carries a handle. In `json` mode the handle mark prefix is stripped from
/// the frame's bytes; in `advanced` mode the descriptor is the mark.
#[cfg(unix)]
fn carries_handle(serialization: Serialization, frame: &mut Frame) -> bool {
    let carries_handle = match serialization {
        Serialization::Advanced => frame.descriptor.is_some(),
        Serialization::Json => frame.bytes.starts_with(HANDLE_FRAME_PREFIX),
    };
    if carries_handle && serialization == Serialization::Json {
        frame.bytes.drain(..HANDLE_FRAME_PREFIX.len());
    }
    carries_handle
}

#[cfg(not(unix))]
fn carries_handle(_: Serialization, _: &mut Frame) -> bool {
    false
}

/// The channel's peer went away: the target loses its channel and emits `disconnect`.
fn disconnect_target(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    target: RootId,
) -> Result<(), String> {
    for (name, value) in [("connected", Value::FALSE), ("channel", Value::NULL)] {
        let key = runtime.string_rooted(name);
        let value = runtime.root(value);
        let result = runtime.set_property_rooted(target, key, value, target);
        runtime.release_root(key);
        runtime.release_root(value);
        result.map_err(|error| runtime.format_error(program, &error.error))?;
    }
    queue_event(runtime, program, target, "disconnect")
}

fn queue_event(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    target: RootId,
    event: &str,
) -> Result<(), String> {
    let emit = runtime
        .host_function(crate::host::shared_vm::operation!("ipcEmit"))
        .map_err(|error| runtime.format_error(program, &error.error))?;
    let receiver = runtime.root(Value::UNDEFINED);
    let target = runtime.root(
        runtime
            .rooted_value(target)
            .ok_or("IPC event target missing")?,
    );
    let event = runtime.string_rooted(event);
    let args = vec![target, event];
    runtime
        .host_mut()
        .shared_state()
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(SharedCallback {
            execution: None,
            callback: emit,
            receiver,
            args,
        });
    Ok(())
}
