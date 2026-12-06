//! Process identity and configuration: `process` itself, its identity fields, clocks, config, facts and versions.

use super::*;
use crate::modules::js::node_state;

/// The process's arguments, executable and ids on `process`. A restored startup snapshot
/// (`Host::resume`) holds another process's, which these replace in place.
pub(super) fn install_identity(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    // A build-time evaluation keeps them unread until the entry reads them, when its gate
    // refuses the initializer: they are this process's, not the image's.
    if crate::aot::prefix::active() {
        set_text(context, process, "arch", process_state::architecture())?;
        set_text(context, process, "platform", &process_state::platform())?;
        let exec_argv = node_state(context).borrow().exec_argv.clone();
        let exec_argv = exec_argv
            .iter()
            .map(|value| context.string_rooted(value))
            .collect::<Vec<_>>();
        let exec_argv = context.array_rooted(&exec_argv)?;
        install(context, process, "execArgv", exec_argv)?;
        let initializer = context.host_function(crate::host::shared_vm::operation!(
            "processIdentityInitialize"
        ))?;
        return context.define_lazy_data_properties_rooted(process, IDENTITY, true, initializer);
    }
    // A startup image's dumping run leaves them all unread, in their eager order: each run that
    // maps the image builds its own at the first read (`refresh_identity`), and a run that
    // never reads them, P0's, never builds them (38K instructions of its start, 2026-11-29).
    if crate::host::startup_image::dumping() {
        let initializer = context.host_function(crate::host::shared_vm::operation!(
            "processIdentityInitialize"
        ))?;
        return context.define_lazy_data_properties_rooted(
            process,
            IMAGE_IDENTITY,
            true,
            initializer,
        );
    }
    install_identity_now(context, process)
}

/// Every member `install_identity_now` defines, in its order: the lazy group a startup image
/// holds.
const IMAGE_IDENTITY: &[&str] = &[
    "argv", "execArgv", "arch", "platform", "execPath", "argv0", "pid", "ppid",
];

/// The members of `install_identity` that a build-time evaluation keeps lazy: the target's
/// architecture and platform are the image's too, as are its Node options (`execArgv`: an
/// image takes none).
const IDENTITY: &[&str] = &["argv", "execPath", "argv0", "pid", "ppid"];

/// `install_identity`'s lazy initializer.
pub(crate) fn initialize_identity(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = process_root(context)?;
    install_identity_now(context, process)?;
    Ok(context.undefined())
}

/// The installed `process`.
pub(crate) fn process_root(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

fn install_identity_now(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    install_argv_arrays(context, process)?;
    set_text(context, process, "arch", process_state::architecture())?;
    set_text(context, process, "platform", &process_state::platform())?;
    let (node_executable, argv0) = exec_paths()?;
    set_text(
        context,
        process,
        "execPath",
        &node_executable.to_string_lossy(),
    )?;
    set_text(context, process, "argv0", &argv0.to_string_lossy())?;
    let pid = context.number(std::process::id() as f64);
    install(context, process, "pid", pid)?;
    #[cfg(unix)]
    let ppid = unsafe { libc::getppid() };
    #[cfg(not(unix))]
    let ppid = 0;
    let ppid = context.number(ppid as f64);
    install(context, process, "ppid", ppid)?;
    Ok(())
}

/// Installs `argv` and `execArgv` as arrays of the host's strings.
fn install_argv_arrays(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let shared_state = node_state(context);
    let argv = shared_state.borrow().process_argv.clone();
    let exec_argv = shared_state.borrow().exec_argv.clone();
    for (name, values) in [
        ("argv", argv.as_slice()),
        ("execArgv", exec_argv.as_slice()),
    ] {
        let values = values
            .iter()
            .map(|value| context.string_rooted(value))
            .collect::<Vec<_>>();
        let values = context.array_rooted(&values)?;
        install(context, process, name, values)?;
    }
    Ok(())
}

/// The `(execPath, argv0)` the process reports. When the host's argv0 is this runtime, both are
/// the runtime's executable; otherwise `execPath` is the executable path and `argv0` the host's.
fn exec_paths() -> Result<(std::path::PathBuf, std::path::PathBuf), RootedError> {
    let executable = crate::shared_run::current_executable()
        .map_err(|error| RootedError::host(error.to_string()))?;
    let host_argv0 = std::env::args_os().next().map(std::path::PathBuf::from);
    // In the parallel harness the runner itself embeds Quench, so its argv0
    // matches current_exe even though the harness selects a separate Node CLI
    // for process.execPath and child launches. A copied quench normally
    // selects itself (or has no override), and remains the runtime in that case.
    let selected_executable_is_distinct = std::env::var_os("QUENCH_NODE_TEST_EXECUTABLE")
        .and_then(|path| std::fs::canonicalize(path).ok())
        .is_some_and(|selected| selected != executable);
    let argv0_is_runtime = !selected_executable_is_distinct
        && host_argv0
            .as_deref()
            .and_then(|argv0| std::fs::canonicalize(argv0).ok())
            .is_some_and(|argv0| argv0 == executable);
    // A copied or renamed quench binary launched by child_process.fork
    // is the actual Node executable for that child. The test-harness override
    // remains useful when Quench is embedded in run-parallel, where argv0 is
    // the harness executable rather than this runtime.
    let node_executable = if argv0_is_runtime {
        executable
    } else {
        crate::shared_run::executable_path()
            .map_err(|error| RootedError::host(error.to_string()))?
    };
    let argv0 = if argv0_is_runtime {
        node_executable.clone()
    } else {
        host_argv0.unwrap_or_else(|| node_executable.clone())
    };
    Ok((node_executable, argv0))
}

/// `install_identity` on the installed `process` (`Host::resume`).
pub(crate) fn refresh_identity(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    // Still unread when the image holds them lazily (`install_identity`).
    if !context.is_pending_lazy_data_property_rooted(process, IMAGE_IDENTITY[0])? {
        install_identity(context, process)?;
    }
    // The bootstrap's process streams describe the builder's descriptors.
    for (name, fd) in [("stdout", STDOUT_FD), ("stderr", STDERR_FD)] {
        let key = context.string_rooted(name);
        let stream = context.get_property_rooted(process, key)?;
        install_terminal(context, stream, fd)?;
    }
    Ok(())
}

/// `process.hrtime` with its `bigint`, and `process.__irMark` under `QUENCH_DEV=ir-mark`.
pub(super) fn install_clocks(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let hrtime = context.host_function_named(
        crate::host::shared_vm::operation!("processHrtime"),
        "hrtime",
    )?;
    let bigint = context.host_function_named(
        crate::host::shared_vm::operation!("processHrtimeBigint"),
        "hrtimeBigInt",
    )?;
    install(context, hrtime, "bigint", bigint)?;
    install(context, process, "hrtime", hrtime)?;
    if quench_runtime::trace::Dev::IrMark.on() {
        let mark = context.host_function(crate::host::shared_vm::operation!("processIrMark"))?;
        install(context, process, "__irMark", mark)?;
    }
    Ok(())
}

/// The key of the slot behind the `globalThis.process` accessor.
const GLOBAL_PROCESS_SLOT: &str = "process";

/// `globalThis.process`'s getter: the slot's current value.
pub(crate) fn global_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let slot = context.host_function_data()?;
    let key = context.string_rooted(GLOBAL_PROCESS_SLOT);
    context.get_property_rooted(slot, key)
}

/// `globalThis.process`'s setter: replaces the slot's value.
pub(crate) fn global_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let slot = context.host_function_data()?;
    let value = match args.first() {
        Some(value) => *value,
        None => context.undefined(),
    };
    install(context, slot, GLOBAL_PROCESS_SLOT, value)?;
    Ok(context.undefined())
}

pub(super) fn define_global_process(
    context: &mut NativeContext<'_>,
    global: RootId,
    process: RootId,
) -> Result<(), RootedError> {
    let object_key = context.string_rooted("Object");
    let object = context.get_property_rooted(global, object_key)?;
    let define_key = context.string_rooted("defineProperty");
    let define = context.get_property_rooted(object, define_key)?;
    let name = context.string_rooted("process");
    // `globalThis.process` is an accessor over one slot, which assignment replaces.
    let slot = context.null_object_rooted()?;
    install(context, slot, GLOBAL_PROCESS_SLOT, process)?;
    let getter = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("processGlobalGet"),
        "get",
        slot,
    )?;
    let setter = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("processGlobalSet"),
        "set",
        slot,
    )?;
    let descriptor = context.object_rooted()?;
    let enumerable = context.boolean(false);
    let configurable = context.boolean(true);
    for (key, value) in [
        ("get", getter),
        ("set", setter),
        ("enumerable", enumerable),
        ("configurable", configurable),
    ] {
        let key = context.string_rooted(key);
        if !context.set_property_rooted(descriptor, key, value, descriptor)? {
            return Err(RootedError::host("cannot define global process descriptor"));
        }
    }
    context.call_rooted(define, object, &[global, name, descriptor])?;
    Ok(())
}

pub(super) fn install_config(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let config = context.object_rooted()?;
    let variables = context.object_rooted()?;
    for (name, fact) in process_state::config_variable_facts() {
        let value = fact_value(context, *fact)?;
        install_frozen(context, variables, name, value)?;
    }
    install_frozen(context, config, "variables", variables)?;
    for object in [variables, config] {
        if !context.prevent_extensions_rooted(object)? {
            return Err(RootedError::host("cannot freeze process.config"));
        }
    }
    install(context, process, "config", config)
}

/// Defines `name` as `Object.freeze` leaves a data property: enumerable, neither writable
/// nor configurable. With `prevent_extensions_rooted` after the last one, the object is
/// frozen without compiling a script to call `Object.freeze` (6 KiB of start-up malloc).
fn install_frozen(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if context.define_data_property_rooted(object, key, value, false, true, false)? {
        Ok(())
    } else {
        Err(RootedError::host(format!(
            "cannot install frozen process.config member {name}"
        )))
    }
}

pub(super) fn install_facts(
    context: &mut NativeContext<'_>,
    process: RootId,
    property: &str,
    facts: &[(&'static str, ProcessFact)],
) -> Result<(), RootedError> {
    let object = context.object_rooted()?;
    for (name, fact) in facts {
        let value = fact_value(context, *fact)?;
        install(context, object, name, value)?;
    }
    install(context, process, property, object)
}

fn fact_value(context: &mut NativeContext<'_>, fact: ProcessFact) -> Result<RootId, RootedError> {
    match fact {
        ProcessFact::SharedOpenSsl => Ok(context.boolean(process_state::shared_openssl())),
        ProcessFact::Boolean(value) => Ok(context.boolean(value)),
        ProcessFact::Number(value) => Ok(context.number(value)),
        ProcessFact::String(value) => Ok(context.string_rooted(value)),
        ProcessFact::StringArray(values) => {
            let values = values
                .iter()
                .map(|value| context.string_rooted(value))
                .collect::<Vec<_>>();
            context.array_rooted(&values)
        }
    }
}

pub(super) fn install_versions(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let versions = context.object_rooted()?;
    for (name, version) in process_state::version_facts() {
        let version = if *name == "openssl" {
            process_state::openssl_version()
        } else {
            (*version).to_owned()
        };
        let value = context.string_rooted(&version);
        let key = context.string_rooted(name);
        context.define_data_property_rooted(versions, key, value, false, true, true)?;
    }
    let key = context.string_rooted("versions");
    context.define_data_property_rooted(process, key, versions, false, true, true)?;
    Ok(())
}

pub(super) fn set_text(
    context: &mut NativeContext<'_>,
    object: RootId,
    property: &str,
    value: &str,
) -> Result<(), RootedError> {
    let value = context.string_rooted(value);
    install(context, object, property, value)
}

pub(super) fn install(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if context.set_property_rooted(object, key, value, object)? {
        Ok(())
    } else {
        Err(RootedError::host(format!(
            "cannot install process binding {name}"
        )))
    }
}

/// Profiling boundary for the per-primitive instruction budget: it does nothing, and callgrind
/// started with `--dump-before=quench_ir_mark` writes the counts since the previous mark.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_ir_mark() {
    std::hint::black_box(());
}

/// `process.__irMark()` (`QUENCH_DEV=ir-mark`): one profiling boundary, `quench_ir_mark`.
pub(crate) fn ir_mark(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    quench_ir_mark();
    Ok(context.undefined())
}

pub(crate) fn uptime(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let seconds = node_state(context).borrow().process_control.uptime();
    Ok(context.number(seconds))
}
