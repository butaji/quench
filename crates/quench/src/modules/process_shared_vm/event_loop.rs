//! The Node event loop: finishing a run, polling I/O, waiting for work and the handles that keep the loop alive.

use super::*;
use crate::modules::js::node_state;

pub(crate) fn get_active_handles(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let handles = {
        let shared = node_state(context);
        let state = shared.borrow();
        state
            .net
            .sockets
            .values()
            .map(|socket| socket.root)
            .chain(state.net.servers.values().map(|server| server.root))
            .collect::<Vec<_>>()
    };
    context.array_rooted(&handles)
}

fn active_network_counts(state: &crate::host::SharedNodeState) -> (usize, usize) {
    let tcp = &state.tcp;
    let active_sockets = state
        .net
        .sockets
        .iter()
        .filter(|(id, socket)| {
            crate::modules::net_shared_vm::socket_has_ref(tcp, **id) == Some(true)
                && (socket.parent_server.is_none()
                    || crate::modules::net_shared_vm::connection_delivery_started(tcp, **id))
        })
        .count()
        + state
            .net
            .closing_sockets
            .keys()
            .filter(|id| crate::modules::net_shared_vm::socket_has_ref(tcp, **id) == Some(true))
            .count();
    let active_servers = state
        .net
        .servers
        .keys()
        .filter(|id| crate::modules::net_shared_vm::listener_has_ref(tcp, **id) == Some(true))
        .count();
    (active_sockets, active_servers)
}

pub(crate) fn get_active_network_resources(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (active_sockets, active_servers) = {
        let shared = node_state(context);
        let state = shared.borrow();
        active_network_counts(&state)
    };
    let mut resources = Vec::with_capacity(active_sockets + active_servers);
    for _ in 0..active_sockets {
        resources.push(context.string_rooted("TCPSocketWrap"));
    }
    for _ in 0..active_servers {
        resources.push(context.string_rooted("TCPServerWrap"));
    }
    context.array_rooted(&resources)
}

/// Finish the entry turn and Node job/exit lifecycle without invalidating callback roots.
pub(crate) fn finish_execution(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    // The run is over: what it touched of the code is not needed for exit, whose own code
    // would otherwise add its pages on top of the run's (a small script's peak).
    crate::host::resident_pages::release_read_only_pages();
    let process_control = runtime
        .host_mut()
        .shared_state()
        .borrow()
        .process_control
        .clone();
    // Top-level execution has returned. Native polling and process lifecycle
    // events run outside that JavaScript resource; queued jobs restore their
    // own captured identity and stores while they execute.
    let native_state = runtime.host_mut().shared_state();
    let _native_context = super::super::async_hooks_shared_vm::enter_context(
        &native_state,
        super::super::async_hooks_state::NATIVE_ASYNC_ID,
    );
    let checkpoint = run_exit_checkpoint(runtime, program, &process_control);
    if process_control.requested_exit_code().is_some() {
        let exit = finish_requested_exit(runtime, program);
        return if process_control.fatal_exception_handler_failed()
            || process_control.fatal_uncaught_requested()
        {
            checkpoint.and(exit)
        } else {
            exit
        };
    }
    let shared_state = runtime.host_mut().shared_state();
    cleanup_environment(runtime, &shared_state);
    let exit_code = match checkpoint {
        Ok(()) => process_control.exit_code().unwrap_or(0),
        Err(_) => {
            process_control.set_exit_code(Some(1));
            1
        }
    };
    let exit = emit_exit(runtime, program, exit_code);

    checkpoint.and(exit)
}

/// The checkpoint that ends a run: a module's jobs, then rounds of the drained checkpoint and
/// `beforeExit` until exit is requested or no referenced work is left.
fn run_exit_checkpoint(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    process_control: &crate::modules::process_state::ProcessControl,
) -> Result<(), String> {
    // ESM evaluation is already a microtask turn. Finish that turn before
    // Node drains nextTick callbacks; CommonJS enters the usual checkpoint.
    if program.is_module() {
        run_host_jobs_with_uncaught(runtime, program)?;
    }
    loop {
        drain_checkpoint(runtime, program)?;
        if process_control.requested_exit_code().is_some() {
            return Ok(());
        }
        emit_before_exit_event(runtime, program, process_control)?;
        let state = runtime.host_mut().shared_state();
        drain_shared_jobs(runtime, program, &state)?;
        if process_control.requested_exit_code().is_some() || !has_referenced_shared_work(&state) {
            return Ok(());
        }
    }
}

/// Emits `beforeExit` with the exit code so far, inside the environment's `BeforeExit` span.
fn emit_before_exit_event(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    process_control: &crate::modules::process_state::ProcessControl,
) -> Result<(), String> {
    let state = runtime.host_mut().shared_state();
    let span = crate::modules::trace_state::EnvironmentSpan::enter(&state, "BeforeExit");
    let code = runtime.root(Value::number(
        process_control.exit_code().unwrap_or(0) as f64
    ));
    let emitted = emit_before_exit(runtime, program, code);
    runtime.release_root(code);
    drop(span);
    emitted
}

fn emit_before_exit(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    code: RootId,
) -> Result<(), String> {
    let Some(process) = shared_process_root(runtime) else {
        return Ok(());
    };
    let key = runtime.string_rooted("emit");
    let operation = runtime.get_property_rooted(process, key);
    runtime.release_root(key);
    let operation = match operation {
        Ok(operation) => operation,
        Err(failure) => return route_callback_failure(runtime, program, failure),
    };
    let event = runtime.string_rooted("beforeExit");
    let callback = crate::modules::shared_event_loop::SharedCallback {
        execution: None,
        callback: operation,
        receiver: process,
        args: vec![event, code],
    };
    let result = call_shared_callback(runtime, program, &callback);
    runtime.release_root(operation);
    runtime.release_root(event);
    result
}

pub(crate) fn finish_requested_exit(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    let process_control = runtime
        .host_mut()
        .shared_state()
        .borrow()
        .process_control
        .clone();
    let shared_state = runtime.host_mut().shared_state();
    cleanup_environment(runtime, &shared_state);
    if process_control.exit_without_event() {
        cleanup_after_exit(runtime);
        return Ok(());
    }
    emit_exit(runtime, program, process_control.exit_code().unwrap_or(0))
}

/// Node's event loop (libuv's phases): each turn runs the timers due when it starts, then
/// polls every I/O source once, then the check phase's immediates queued before it began;
/// with nothing ready and no immediate pending it sleeps until a timer or I/O. Ticks and
/// microtasks run after every callback.
fn drain_checkpoint(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    let shared_state = runtime.host_mut().shared_state();
    super::super::performance_binding_shared_vm::mark_loop_start(runtime)?;
    loop {
        drain_shared_jobs(runtime, program, &shared_state)?;
        let ran_timer = run_due_timers(runtime, program, &shared_state)?;
        let polled = poll_io(runtime, program, &shared_state)?;
        if !has_referenced_shared_work(&shared_state) {
            release_unreferenced_shared_callbacks(runtime, &shared_state);
            break;
        }
        let ran_immediate = run_check_phase(runtime, program, &shared_state)?;
        if ran_timer || polled || ran_immediate {
            continue;
        }
        if !has_referenced_shared_work(&shared_state) {
            release_unreferenced_shared_callbacks(runtime, &shared_state);
            break;
        }
        wait_for_work(&shared_state);
    }
    Ok(())
}

/// The poll phase: every I/O source once, each followed by its ticks and microtasks; whether
/// any made progress.
fn poll_io(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    // A build-time evaluation ends where the run would first wait for stdin (`aot::prefix`).
    if crate::aot::prefix::armed()
        && crate::modules::process_stdin_shared_vm::has_work(&shared_state.borrow().stdin)
    {
        let alone = !has_work_besides_stdin(shared_state);
        return Err(crate::aot::prefix::reach_wait(runtime, program, alone));
    }
    let notified = crate::modules::napi::wake_notifications();
    shared_state
        .borrow_mut()
        .scheduler
        .release_parked_immediates(notified);
    let mut progressed = poll_host_sources(runtime, program, shared_state)?;
    progressed |= poll_transport_sources(runtime, program, shared_state)?;
    progressed |= poll_watch_sources(runtime, program, shared_state)?;
    Ok(progressed)
}

/// The standard input, signal, pipe and child-process sources, polled before the transport.
fn poll_host_sources(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let ran = crate::modules::process_stdin_shared_vm::poll(runtime)?;
    let mut progressed = settle_poll(runtime, program, shared_state, ran)?;
    let ran = poll_process_signals(runtime, program, shared_state)?;
    progressed |= settle_poll(runtime, program, shared_state, ran)?;
    let ran = crate::modules::pipe_binding::poll(runtime, program)?;
    progressed |= settle_poll(runtime, program, shared_state, ran)?;
    // A source polls where its host links it (`HostPollers`, which an image's catalog names by
    // reach) and its module opened it (`SharedNodeState::poll_on`).
    let pollers = runtime.host_mut().capabilities().pollers;
    progressed |= poll_opened_sources(
        runtime,
        program,
        shared_state,
        [
            (PollSlot::ChildIpc, pollers.child_ipc),
            (PollSlot::Child, pollers.child_process),
            (PollSlot::Cares, pollers.carriers),
        ],
    )?;
    Ok(progressed)
}

/// The transport, then the callback-driven sources. Each turn of the loop is a collection
/// safepoint, once its network writes have gone out: its callbacks and jobs may reach no back
/// edge (a promise-driven stream), so a due collection would otherwise wait for guest code that
/// loops. Nothing runs here, and every value is a root.
fn poll_transport_sources(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let pollers = runtime.host_mut().capabilities().pollers;
    let mut progressed = false;
    if let Some(poll) = pollers.transport {
        let ran = poll(runtime, program)?;
        runtime
            .collect_if_due(program)
            .map_err(|error| error.to_string())?;
        progressed |= settle_poll(runtime, program, shared_state, ran)?;
    }
    progressed |= poll_opened_sources(
        runtime,
        program,
        shared_state,
        [
            (PollSlot::Napi, pollers.napi),
            (PollSlot::Worker, pollers.worker),
            (PollSlot::Dns, pollers.dns),
        ],
    )?;
    Ok(progressed)
}

/// The file watchers and the HMR source, each polled while it holds referenced work.
fn poll_watch_sources(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let mut progressed = false;
    if has_referenced_shared_work(shared_state) {
        let ran = super::super::fs_watch_shared_vm::poll(runtime, program)?;
        progressed |= settle_poll(runtime, program, shared_state, ran)?;
    }
    if has_referenced_shared_work(shared_state) {
        let ran = super::super::fs_stat_watch_shared_vm::poll(runtime, program)?;
        progressed |= settle_poll(runtime, program, shared_state, ran)?;
    }
    let ran = poll_source(runtime, program, shared_state, PollSlot::Hmr)?;
    progressed |= settle_poll(runtime, program, shared_state, ran)?;
    Ok(progressed)
}

/// Polls each listed source its host links and its module opened, in order, settling after each.
fn poll_opened_sources<const N: usize>(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    sources: [(PollSlot, Option<crate::host::node_host::HostPoller>); N],
) -> Result<bool, String> {
    let mut progressed = false;
    for (slot, poll) in sources {
        let opened = |slot| shared_state.borrow().poll_source(slot).is_some();
        let Some(poll) = poll.filter(|_| opened(slot)) else {
            continue;
        };
        let ran = poll(runtime, program)?;
        progressed |= settle_poll(runtime, program, shared_state, ran)?;
    }
    Ok(progressed)
}

/// Settles one poll: when it ran, its ticks and microtasks drain before the next source is
/// polled. Its result passes through.
fn settle_poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    ran: bool,
) -> Result<bool, String> {
    if ran {
        drain_shared_jobs(runtime, program, shared_state)?;
    }
    Ok(ran)
}

/// Polls the source its module set in `slot` (`SharedNodeState::poll_on`); `false` for none.
fn poll_source(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    slot: PollSlot,
) -> Result<bool, String> {
    let source = shared_state.borrow().poll_source(slot);
    source.map_or(Ok(false), |poll| poll(runtime, program, shared_state))
}

/// The poll phase's wait with nothing ready: until the next timer, or for polled I/O at the
/// subsystems' poll interval. Polled I/O whose every source a watched descriptor signals
/// (`has_unwatched_shared_work`) waits for that readiness or the next timer, not the interval:
/// an idle server sleeps instead of polling every source a thousand times a second.
fn wait_for_work(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) {
    let next_timer = shared_state.borrow().scheduler.next_shared_timer_due();
    let poll_interval = crate::modules::net_shared_vm::poll_interval()
        .min(crate::modules::child_process_shared_vm::poll_interval());
    let polled = has_polled_shared_work(shared_state);
    if let Some(due) = next_timer {
        if !polled && quench_runtime::clock::skip_to(due) {
            return;
        }
    }
    let until_timer =
        next_timer.map(|due| due.saturating_duration_since(quench_runtime::clock::instant_now()));
    let wait = match until_timer {
        Some(delay) if !polled => Some(delay),
        _ if polled && !has_unwatched_shared_work(shared_state) => until_timer,
        Some(delay) => Some(delay.min(poll_interval)),
        None => Some(poll_interval),
    };
    if wait.is_some_and(|wait| wait.is_zero()) {
        return;
    }
    #[cfg(unix)]
    let extra = shared_state.borrow().child_output_descriptors();
    #[cfg(not(unix))]
    let extra = Vec::new();
    let control = shared_state.borrow().process_control.clone();
    let started = std::time::Instant::now();
    crate::modules::net_shared_vm::wait_ready(&shared_state.borrow().tcp, &extra, wait);
    control.record_event_loop_idle(started.elapsed());
}

pub(super) fn has_referenced_shared_work(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> bool {
    crate::modules::process_stdin_shared_vm::has_work(&shared_state.borrow().stdin)
        || has_work_besides_stdin(shared_state)
}

/// Whether referenced work other than standard input is pending: a polled source, a timer or an
/// immediate. A build-time run that waits with none proves stdin its sole source (`aot::prefix::reach_wait`).
fn has_work_besides_stdin(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    has_polled_work_besides_stdin(shared_state)
        || shared_state.borrow().scheduler.has_refed_shared_timers()
        || shared_state
            .borrow()
            .scheduler
            .has_refed_shared_immediates()
}

/// Whether referenced work other than timers and immediates is pending: work the loop polls
/// for at the subsystems' poll interval. Without it the loop sleeps until the next timer.
fn has_polled_shared_work(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    crate::modules::process_stdin_shared_vm::has_work(&shared_state.borrow().stdin)
        || has_polled_work_besides_stdin(shared_state)
}

/// The polled sources other than standard input (`has_polled_shared_work`).
fn has_polled_work_besides_stdin(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    crate::modules::dns_shared_vm::has_work(shared_state)
        || has_polled_io_work(shared_state)
        || has_polled_watch_work(shared_state)
}

/// Whether a pipe, socket, child process, napi, worker or DNS source has work to poll.
fn has_polled_io_work(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    has_unwatched_io_work(shared_state)
        || crate::modules::net_shared_vm::has_work(&shared_state.borrow().tcp)
        || shared_state.borrow().scheduler.has_parked_immediates()
}

/// Whether polled work has a source no descriptor of the idle wait signals
/// (`net_shared_vm::wait_ready`), which bounds the wait by the poll interval.
fn has_unwatched_shared_work(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    crate::modules::process_stdin_shared_vm::has_work(&shared_state.borrow().stdin)
        || crate::modules::dns_shared_vm::has_work(shared_state)
        || has_polled_watch_work(shared_state)
        || has_unwatched_io_work(shared_state)
}

/// The polled I/O no watched descriptor signals: every source but the transport's open listeners
/// and delivered sockets (`net_shared_vm::has_unwatched_work`), and parked polls, which the pool's
/// wake descriptor releases.
fn has_unwatched_io_work(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    crate::modules::pipe_binding::has_work(&shared_state.borrow())
        || shared_state.borrow().udp.has_work()
        || shared_state.borrow().dns.has_work()
        || crate::modules::child_process_ipc_shared_vm::has_work(&shared_state.borrow())
        || crate::modules::child_process_shared_vm::has_pending(shared_state)
        || crate::modules::net_shared_vm::has_unwatched_work(&shared_state.borrow().tcp)
        || crate::modules::napi::has_work()
        || (shared_state.borrow().scheduler.has_parked_immediates()
            && crate::modules::napi::wake_fd().is_none())
        || crate::modules::worker_shared_vm::has_work(shared_state)
}

/// Whether a file watcher has work, or the HMR watcher, which keeps the process alive as a
/// file watch does.
fn has_polled_watch_work(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> bool {
    super::super::fs_watch_shared_vm::has_work(&shared_state.borrow().fs_watch)
        || super::super::fs_stat_watch_shared_vm::has_work(&shared_state.borrow().fs_stat_watch)
        || shared_state.borrow().hmr.is_some()
}

#[cfg(test)]
#[path = "event_loop/tests.rs"]
mod tests;
