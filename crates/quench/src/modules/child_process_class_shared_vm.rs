//! `child_process`'s public surface: the ChildProcess class, its stdio streams, and the
//! `spawn`/`fork`/`*Sync` entry points, over the host's child process operations. The
//! operations own the OS process and its pipes; a ChildProcess projects their events
//! (`__quenchDispatch`) onto its streams and its own `exit`/`close` events.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::js::node_state;
use crate::modules::js::{Context, Done, FOURTH_ARGUMENT, Outcome, THIRD_ARGUMENT, arg, call_method, get, is_nullish, is_undefined, methods, put};
use quench_runtime::{RootId, RootedError};

#[path = "child_process_class_shared_vm/launch.rs"]
mod launch;
#[path = "child_process_class_shared_vm/lifecycle.rs"]
mod lifecycle;
#[path = "child_process_class_shared_vm/streams.rs"]
mod streams;

pub(crate) use launch::{exec_file_sync, exec_sync, fork, spawn, spawn_sync};
pub(crate) use lifecycle::{
    abort, dispose_method, kill, reference_method, report_error, timeout, unreference_method,
};
use lifecycle::{exited, kill_signal_option, subscribe_abort, subscribe_timeout};
use streams::{attach_streams, stream_event};
pub(crate) use streams::{
    destroy_receiver, extra_final, extra_read, extra_write, input_destroy, input_final,
    input_write, output_read,
};

/// The child's host id and its timeout and abort subscriptions.
const CHILD_ID: &str = "__quenchChildId";
const TIMEOUT_TIMER: &str = "__quenchTimeout";
const ABORT_SIGNAL: &str = "__quenchAbortSignal";
const ABORT_HANDLER: &str = "__quenchAbortHandler";
/// The signal a kill, timeout or abort sends unless told otherwise.
const DEFAULT_KILL_SIGNAL: &str = "SIGTERM";
/// The first stdio index past stdin, stdout and stderr.
const FIRST_EXTRA_STDIO: usize = 3;
pub(crate) const STDIN: usize = 0;
pub(crate) const STDOUT: usize = 1;
pub(crate) const STDERR: usize = 2;
/// The shells `shell: true` selects.
const POSIX_SHELL: &str = "/bin/sh";
const ANDROID_SHELL: &str = "/system/bin/sh";
const WINDOWS_SHELL: &str = "cmd.exe";

fn operation(c: &mut Context<'_>, name: quench_runtime::HostFunctionId) -> Outcome {
    c.host_function(name)
}

/// Call the host operation `name` with `args`.
fn invoke(c: &mut Context<'_>, name: quench_runtime::HostFunctionId, args: &[RootId]) -> Outcome {
    let function = operation(c, name)?;
    let undefined = c.undefined();
    c.call_rooted(function, undefined, args)
}

fn closure(
    c: &mut Context<'_>,
    name: quench_runtime::HostFunctionId,
    captures: &[RootId],
) -> Outcome {
    let data = c.array_rooted(captures)?;
    c.host_function_with_data(name, data)
}

fn capture(c: &mut Context<'_>, index: usize) -> Outcome {
    let data = c.host_function_data()?;
    get(c, data, &index.to_string())
}

fn stream_class(c: &mut Context<'_>, name: &str) -> Outcome {
    let stream = crate::host::shared_vm::commonjs::stream_module(c)?;
    get(c, stream, name)
}

fn process(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    get(c, global, "process")
}

/// The public module object, built once with the classes it exports.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let emitter_api = node_state(c)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventEmitter configuration missing"))?;
    let emitter = get(c, emitter_api, "emitterCtor")?;
    let dispose_key = get(c, emitter_api, "disposeKey")?;
    let child_process = child_process_class(c, emitter, dispose_key)?;
    let module = c.object_rooted()?;
    let fork_child = c.host_function_named(
        crate::host::shared_vm::operation!("childProcessForkChild"),
        "_forkChild",
    )?;
    put(c, module, "_forkChild", fork_child)?;
    put(c, module, "ChildProcess", child_process)?;
    let spawn = spawn_export(c, child_process)?;
    let global = c.global_root()?;
    let buffer = get(c, global, "Buffer")?;
    let exec = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("exec"),
        "exec",
        module,
    )?;
    put(c, module, "exec", exec)?;
    let exec_file = super::child_process_exec_shared_vm::function(c, spawn, buffer)?;
    put(c, module, "execFile", exec_file)?;
    let spawn_sync = sync_exports(c, module, buffer)?;
    fork_export(c, module, buffer, spawn)?;
    put(c, module, "spawn", spawn)?;
    put(c, module, "spawnSync", spawn_sync)?;
    super::child_process_exec_shared_vm::install_promisified(c, &[exec, exec_file])?;
    Ok(module)
}

/// The ChildProcess class: its prototype chain, its methods, and disposal.
fn child_process_class(c: &mut Context<'_>, emitter: RootId, dispose_key: RootId) -> Outcome {
    let child_process = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("childProcessClassConstruct"),
        "ChildProcess",
        emitter,
    )?;
    let prototype = get(c, child_process, "prototype")?;
    let emitter_prototype = get(c, emitter, "prototype")?;
    c.set_prototype_rooted(prototype, emitter_prototype)?;
    c.set_prototype_rooted(child_process, emitter)?;
    define_spawn_method(c, prototype)?;
    define_child_methods(c, prototype, dispose_key)?;
    Ok(child_process)
}

/// The prototype's `kill`, `ref`, `unref` and internal dispatch methods, and its disposer.
fn define_child_methods(c: &mut Context<'_>, prototype: RootId, dispose_key: RootId) -> Done {
    methods(
        c,
        prototype,
        &[
            (
                "kill",
                crate::host::shared_vm::operation!("childProcessKill"),
            ),
            ("ref", crate::host::shared_vm::operation!("childProcessRef")),
            (
                "unref",
                crate::host::shared_vm::operation!("childProcessUnref"),
            ),
            (
                "__quenchDispatch",
                crate::host::shared_vm::operation!("childProcessDispatch"),
            ),
        ],
    )?;
    let dispose = c.host_function_named(
        crate::host::shared_vm::operation!("childProcessDisposeMethod"),
        "[Symbol.dispose]",
    )?;
    define_data(c, prototype, &[(Key::Rooted(dispose_key), dispose)], Attrs::HIDDEN)
}

/// The prototype's `spawn`, which starts the child through the initializer.
fn define_spawn_method(c: &mut Context<'_>, prototype: RootId) -> Done {
    let initialize =
        c.host_function(crate::host::shared_vm::operation!("childProcessInitialize"))?;
    let spawn_method = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("childProcessPrototypeSpawn"),
        "spawn",
        initialize,
    )?;
    let key = c.string_rooted("spawn");
    define_data(c, prototype, &[(Key::Rooted(key), spawn_method)], Attrs::HIDDEN)?;
    Ok(())
}

/// The public `spawn`: the native spawn over the ChildProcess constructor.
fn spawn_export(c: &mut Context<'_>, child_process: RootId) -> Outcome {
    let spawn_data = c.object_rooted()?;
    put(c, spawn_data, "constructor", child_process)?;
    let native_spawn = c.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessConstruct"),
        spawn_data,
    )?;
    c.host_function_named_with_data(
        crate::host::shared_vm::operation!("childProcessSpawnPublic"),
        "spawn",
        native_spawn,
    )
}

/// `spawnSync`, and `execSync` and `execFileSync` over it, which are put on `module`.
fn sync_exports(c: &mut Context<'_>, module: RootId, buffer: RootId) -> Outcome {
    let buffer_prototype = get(c, buffer, "prototype")?;
    let native_sync = c.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessSpawnSync"),
        buffer_prototype,
    )?;
    let spawn_sync = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("childProcessSpawnSyncPublic"),
        "spawnSync",
        native_sync,
    )?;
    let sync_data = c.array_rooted(&[spawn_sync])?;
    for (name, operation) in [
        (
            "execFileSync",
            crate::host::shared_vm::operation!("childProcessExecFileSync"),
        ),
        (
            "execSync",
            crate::host::shared_vm::operation!("childProcessExecSync"),
        ),
    ] {
        let function = c.host_function_named_with_data(operation, name, sync_data)?;
        put(c, module, name, function)?;
    }
    Ok(spawn_sync)
}

/// `fork`, planned by the fork plan over `Buffer.isBuffer` and started through `spawn`.
fn fork_export(c: &mut Context<'_>, module: RootId, buffer: RootId, spawn: RootId) -> Done {
    let is_buffer = get(c, buffer, "isBuffer")?;
    let fork_plan = c.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessForkPlan"),
        is_buffer,
    )?;
    let fork_data = c.array_rooted(&[fork_plan, spawn])?;
    let fork = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("childProcessFork"),
        "fork",
        fork_data,
    )?;
    put(c, module, "fork", fork)
}

/// `new ChildProcess()`.
pub(crate) fn construct(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let emitter = c.host_function_data()?;
    c.call_rooted(emitter, this, &[])?;
    let no = c.boolean(false);
    let null = c.null();
    put(c, this, "connected", no)?;
    put(c, this, "signalCode", null)?;
    put(c, this, "exitCode", null)?;
    put(c, this, "killed", no)?;
    put(c, this, "spawnfile", null)?;
    Ok(this)
}

/// `__quenchDispatch(type, value, value2)`: one host event for this child.
pub(crate) fn dispatch(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (kind, value, value2) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARGUMENT));
    let kind = c.to_string(kind)?;
    match kind.as_str() {
        "exit" => exited(c, this, value, value2)?,
        "close" => {
            let event = c.string_rooted("close");
            call_method(c, this, "emit", &[event, value, value2])?;
        }
        _ => stream_event(c, this, &kind, value, value2)?,
    }
    Ok(c.undefined())
}

/// `initialize(file, args, started, options)` with the child as receiver: its streams,
/// its host registration, and its abort and timeout subscriptions.
pub(crate) fn initialize(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (spawn_args, started, options) =
        (arg(c, args, 1), arg(c, args, THIRD_ARGUMENT), arg(c, args, FOURTH_ARGUMENT));
    attach_pid(c, this, started)?;
    let id = get(c, started, "id")?;
    define_data(c, this, &[(Key::Name(CHILD_ID), id)], Attrs::HIDDEN)?;
    let streams = attach_streams(c, this, id, started)?;
    let error_code = get(c, started, "errorCode")?;
    let failed = c.truthy_rooted(error_code)?;
    report_spawn(c, SpawnReport { this, started, spawn_args, id, streams, failed })?;
    if !c.is_object_rooted(options)? {
        return Ok(c.undefined());
    }
    subscribe_options(c, this, options, failed)?;
    Ok(c.undefined())
}

/// What the host learns of a spawn attempt: the child, its start record and its streams.
struct SpawnReport {
    this: RootId,
    started: RootId,
    spawn_args: RootId,
    id: RootId,
    streams: [RootId; 3],
    failed: bool,
}

/// Reports a failed spawn to the host, or registers a started child with its streams.
fn report_spawn(c: &mut Context<'_>, report: SpawnReport) -> Done {
    let SpawnReport { this, started, spawn_args, id, streams: [stdin, stdout, stderr], failed } =
        report;
    if failed {
        invoke(
            c,
            crate::host::shared_vm::operation!("childProcessSpawnFailed"),
            &[this, started, spawn_args],
        )?;
        return Ok(());
    }
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessRegister"),
        &[id, this, stdout, stderr, stdin],
    )?;
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessSpawnSucceeded"),
        &[this],
    )?;
    Ok(())
}

/// Subscribes the child to the abort signal and timeout named by its spawn `options`.
fn subscribe_options(c: &mut Context<'_>, this: RootId, options: RootId, failed: bool) -> Done {
    let kill_signal = kill_signal_option(c, options)?;
    subscribe_abort(c, this, options, kill_signal)?;
    subscribe_timeout(c, this, options, kill_signal, failed)
}

/// The child's `pid`, which is undefined when the host reports none.
fn attach_pid(c: &mut Context<'_>, this: RootId, started: RootId) -> Done {
    let pid = get(c, started, "pid")?;
    let pid = if is_nullish(c, pid) {
        c.undefined()
    } else {
        pid
    };
    put(c, this, "pid", pid)
}
