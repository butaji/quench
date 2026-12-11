//! Pipe progress on the event loop: `poll` collects what each pipe moved, reports writes and
//! reads to their handles, and `has_work` says whether any pipe still has I/O to do.
use super::error_status;
use super::reads::{deliver_chunk, deliver_end};
use super::WriteRequest;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::ipc_pipe::Progress;
use quench_runtime::{RootId, Runtime, Value};
use std::{cell::RefCell, rc::Rc};

pub(crate) fn poll(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    let shared = runtime.host_mut().shared_state();
    prune_identities(runtime, &shared);
    let deliveries = collect_progress(&shared);
    let did = !deliveries.is_empty();
    for (handle, progress) in deliveries {
        for completion in progress.writes {
            let status = completion.error.map_or(0, |e| error_status(&e));
            let status = runtime.root(Value::number(status as f64));
            let request = completion.request;
            let resource = request
                .lease
                .resource()
                .ok_or("queued Pipe request detached")?;
            queue_runtime(
                runtime,
                program,
                crate::host::shared_vm::operation!("nativePipeWriteComplete"),
                handle,
                &[request.root, status],
                Some((resource.id, request.root)),
            )?;
            runtime.release_root(status);
            runtime.release_root(request.root);
        }
        for chunk in progress.reads {
            deliver_chunk(runtime, program, &shared, handle, chunk)?;
        }
        if progress.eof || progress.error.is_some() {
            deliver_end(runtime, program, handle)?;
        }
    }
    Ok(did)
}

/// Drops the identities of receivers the host has collected, keeping the live ones.
fn prune_identities(runtime: &mut Runtime<NodeHost>, shared: &Rc<RefCell<SharedNodeState>>) {
    let identities = std::mem::take(&mut shared.borrow_mut().native.pipe.identities);
    let mut live = Vec::with_capacity(identities.len());
    for (weak, id) in identities {
        if runtime.host_weak_root_is_live(weak) {
            live.push((weak, id));
        } else {
            runtime.release_host_weak_root(weak);
            debug_assert!(
                !shared.borrow().native.pipe.entries.contains_key(&id),
                "live native Pipe owns strong receiver"
            );
        }
    }
    shared.borrow_mut().native.pipe.identities = live;
}

/// The endpoints whose pipes moved something: reads, writes, end-of-stream or an error.
fn collect_progress(
    shared: &Rc<RefCell<SharedNodeState>>,
) -> Vec<(RootId, Progress<WriteRequest>)> {
    let mut state = shared.borrow_mut();
    let mut deliveries = Vec::new();
    for entry in state.native.pipe.entries.values_mut() {
        if let Some(pipe) = &mut entry.pipe {
            let progress = pipe.progress();
            if !progress.reads.is_empty()
                || !progress.writes.is_empty()
                || progress.eof
                || progress.error.is_some()
            {
                deliveries.push((entry.owner, progress));
            }
        }
    }
    deliveries
}

/// Queues `op` on the owner's next tick, with its `args` and an optional operation execution.
fn queue_runtime(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    op: quench_runtime::HostFunctionId,
    handle: RootId,
    args: &[RootId],
    execution: Option<(u64, RootId)>,
) -> Result<(), String> {
    let callback = runtime
        .host_function(op)
        .map_err(|e| runtime.format_error(program, &e.error))?;
    let receiver = runtime.root(
        runtime
            .rooted_value(handle)
            .ok_or("Pipe callback owner missing")?,
    );
    let arguments = root_arguments(runtime, args)?;
    let execution = request_execution(runtime, execution);
    runtime
        .host_mut()
        .shared_state()
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(crate::modules::shared_event_loop::SharedCallback {
            execution,
            callback,
            receiver,
            args: arguments,
        });
    Ok(())
}

/// The operation execution a queued request runs under, its resource rooted in the runtime.
fn request_execution(
    runtime: &mut Runtime<NodeHost>,
    execution: Option<(u64, RootId)>,
) -> Option<crate::modules::shared_event_loop::CallbackExecution> {
    execution.map(
        |(id, resource)| crate::modules::shared_event_loop::CallbackExecution {
            lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
            optional_callback: None,
            id,
            resource: runtime.root(
                runtime
                    .rooted_value(resource)
                    .expect("request owns resource"),
            ),
        },
    )
}

/// Roots each of `args` in the runtime, in order.
fn root_arguments(runtime: &mut Runtime<NodeHost>, args: &[RootId]) -> Result<Vec<RootId>, String> {
    let mut arguments = Vec::new();
    for arg in args {
        arguments.push(
            runtime.root(
                runtime
                    .rooted_value(*arg)
                    .ok_or("Pipe callback argument missing")?,
            ),
        );
    }
    Ok(arguments)
}

pub(crate) fn has_work(state: &SharedNodeState) -> bool {
    state
        .native
        .pipe
        .entries
        .values()
        .any(|e| e.pipe.as_ref().is_some_and(|p| p.has_work()))
}
