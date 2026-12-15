use super::*;
use crate::modules::shared_event_loop::SharedCallback;
use crate::modules::trace_state::EnabledTracing;
use crate::modules::util_shared_vm::UtilIntrinsics;
use quench_runtime::{Engine, RootId, Runtime};

const TEST_HANDLE_ID: u64 = crate::handle_table::test_handle(1);

fn dummy_child_process(root: RootId) -> SharedChildProcess {
    let (sender, _) = std::sync::mpsc::channel();
    let (_, events) = std::sync::mpsc::channel();
    SharedChildProcess {
        cancel: crate::modules::child_process_shared_vm::Cancellation::OwnedChild(sender),
        handle_phase: ChildHandlePhase::Open,
        referenced: crate::modules::handle_state::RefState::Referenced,
        close: CloseEvent::Pending,
        child: Some(root),
        stdout: None,
        stderr: None,
        #[cfg(unix)]
        stdout_pipe: crate::modules::child_process_output_shared_vm::Output::new(None),
        #[cfg(unix)]
        stderr_pipe: crate::modules::child_process_output_shared_vm::Output::new(None),
        stdin_stream: None,
        stdin: crate::modules::child_process_input_shared_vm::Input::new(None),
        #[cfg(unix)]
        extra_inputs: Vec::new(),
        #[cfg(unix)]
        extra_outputs: Vec::new(),
        ipc: None,
        ipc_pipe: None,
        events,
        reap: None,
        stdout_terminal: false,
        stderr_terminal: false,
    }
}

fn seed_net_and_process_roots(state: &mut SharedNodeState, root: RootId) {
    state.net.sockets.insert(
        TEST_HANDLE_ID,
        NetSocket {
            root,
            encoding: None,
            parent_server: None,
            write_callbacks: Default::default(),
        },
    );
    state.net.closing_sockets.insert(TEST_HANDLE_ID, root);
    state.net.socket_close_completed = Some(root);
    state.net.servers.insert(
        TEST_HANDLE_ID,
        NetServer {
            root,
            listener: TEST_HANDLE_ID,
            connections: Default::default(),
            phase: NetServerPhase::Listening,
        },
    );
    state
        .child_processes
        .insert(dummy_child_process(root));
}

fn seed_vm_roots(state: &mut SharedNodeState, root: RootId, trace_log_path: &std::path::Path) {
    state.intrinsics.util = Some(UtilIntrinsics {
        module: root,
        inspect: root,
        formatters: root,
        primordials: root,
    });
    seed_net_and_process_roots(state, root);
    state.loader.hmr = Some(crate::host::hmr::HmrState::new(std::path::PathBuf::from(
        "hmr-entry.js",
    )));
    state.modules.trace.configure(&[
        format!("--trace-event-file-pattern={}", trace_log_path.display()),
        "--trace-event-categories=node.async_hooks".into(),
    ]);
    state.modules.trace.enabled.insert(
        TEST_HANDLE_ID,
        EnabledTracing {
            retained: root,
            categories: vec!["node".into()],
        },
    );
    state.scheduler.queue_shared_next_tick(SharedCallback {
        execution: None,
        callback: root,
        receiver: root,
        args: Vec::new(),
    });
}

fn assert_vm_roots_cleared(state: &SharedNodeState) {
    assert!(state.intrinsics.util.is_none());
    assert!(state.apis.node_error_api.is_none());
    assert!(state.net.sockets.is_empty());
    assert!(state.net.closing_sockets.is_empty());
    assert!(state.net.socket_close_completed.is_none());
    assert!(state.net.servers.is_empty());
    assert!(state.child_processes.is_empty());
    assert!(state.loader.hmr.is_none());
    assert!(state.modules.trace.enabled.is_empty());
    assert!(state.modules.trace.category_buffers.is_empty());
    assert!(!state.scheduler.has_shared_next_ticks());
    assert!(!state.scheduler.has_refed_shared_timers());
    assert!(!state.scheduler.has_refed_shared_immediates());
    assert!(!state.async_hooks.has_visible_store());
}

fn run_program_for_reset_test(trace_log_path: &std::path::Path) -> Runtime<NodeHost> {
    let host = NodeHost::new(vec!["quench".into()])
        .with_exec_argv(vec![
            "--expose-gc".into(),
            format!("--trace-event-file-pattern={}", trace_log_path.display()),
        ])
        .unwrap();
    let mut runtime = Runtime::new(host);
    let program = Engine::specialize(
        "try { new (process.getBuiltinModule('url').URL)('invalid'); } catch {} const ah = process.getBuiltinModule('async_hooks'); new ah.AsyncLocalStorage().enterWith({ x: 1 });",
        "reset-vm-roots.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    runtime
}

#[test]
fn reset_cached_vm_roots_clears_vm_handles_and_preserves_host_config() {
    let trace_log_path =
        std::env::temp_dir().join(format!("quench-reset-vm-roots-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&trace_log_path);
    let mut runtime = run_program_for_reset_test(&trace_log_path);
    let root = runtime.string_rooted("root");
    let shared = runtime.host_mut().shared_state();
    let mut state = shared.borrow_mut();
    seed_vm_roots(&mut state, root, &trace_log_path);
    assert!(state.apis.node_error_api.is_some());
    assert!(state.async_hooks.has_visible_store());

    let cwd_before = state.cwd.path();
    let expose_gc_before = state.config.cli.expose_gc;
    let exec_argv_before = state.exec_argv.clone();
    let next_async_id_before = state.async_hooks.identity().allocate_async_id();
    let immediate_id_before = state.scheduler.reserve_shared_immediate_id().unwrap();

    state.reset_cached_vm_roots();

    assert_vm_roots_cleared(&state);
    assert_eq!(state.cwd.path(), cwd_before);
    assert_eq!(state.config.cli.expose_gc, expose_gc_before);
    assert_eq!(state.exec_argv, exec_argv_before);
    assert_eq!(
        state.modules.trace.enabled_categories().as_deref(),
        Some("node.async_hooks")
    );
    assert!(state.async_hooks.identity().allocate_async_id() > next_async_id_before);
    assert!(state.scheduler.reserve_shared_immediate_id().unwrap() > immediate_id_before);

    drop(state);
    drop(runtime);
    let _ = std::fs::remove_file(&trace_log_path);
}
