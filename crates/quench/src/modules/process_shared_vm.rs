//! Shared-VM bindings for the existing process state, extended as APIs migrate.

use crate::modules::event_target_shared_vm::{Attrs, Attr, DataValue, Key, Member, install_members};
use crate::host::node_host::PollSlot;
use crate::modules::process_state::{self, ProcessFact, UnhandledRejectionMode};
use crate::{host::node_host::NodeHost, modules::js::node_state};
use quench_runtime::{
    NativeArithmetic, NativeContext, PromiseRejectionEvent, RootId, RootedError, Value,
};
use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

mod callbacks;
pub(crate) use callbacks::*;
mod credentials;
pub(crate) use credentials::*;
mod env;
pub(crate) use env::*;
mod event_loop;
pub(crate) use event_loop::*;
mod exit;
pub(crate) use exit::*;
mod groups;
pub(crate) use groups::*;
mod identity;
pub(crate) use identity::*;
mod rejections;
use rejections::*;
mod signals;
pub(crate) use signals::*;
mod stdio;
pub(crate) use stdio::*;
mod timers;
pub(crate) use timers::*;
mod uncaught;
pub(crate) use uncaught::*;
mod warnings;
pub(crate) use warnings::*;
mod working_state;
pub(crate) use working_state::*;

pub(crate) fn collect_garbage(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let started = std::time::Instant::now();
    context.collect()?;
    crate::modules::performance_binding_shared_vm::notify_forced_gc(
        context,
        started.elapsed().as_secs_f64() * quench_runtime::units::MILLISECONDS_PER_SECOND,
    )?;
    Ok(context.undefined())
}

const STDOUT_FD: i32 = 1;
const STDERR_FD: i32 = 2;
use crate::CASE_RESULT_ENV;
const MAX_SAFE_EXIT_CODE: f64 = quench_runtime::units::MAX_SAFE_INTEGER;
const UNHANDLED_REJECTION_CLI_GUIDANCE: &str = "To terminate the node process on unhandled promise rejection, use the CLI flag `--unhandled-rejections=strict` (see https://nodejs.org/api/cli.html#cli_unhandled_rejections_mode).";

pub(crate) fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    node_state(context).borrow_mut().scheduler.reset_shared();
    let process = context.object_rooted()?;
    install_capture_state(context)?;
    install_exit_and_streams(context, process)?;
    install_methods(context, process)?;
    install_control_methods(context, process)?;
    install_clocks(context, process)?;
    install_run_state(context, process)?;
    super::child_process_ipc_shared_vm::initialize(context)?;
    install_environment(context, process)?;
    publish(context, process)
}

/// The uncaught-exception capture state (`setUncaughtExceptionCaptureCallback`).
fn install_capture_state(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let capture_state = context.object_rooted()?;
    let null = context.null();
    let auxiliary = context.array_rooted(&[])?;
    let report_flag = context.boolean(false);
    for (name, value) in [
        ("captureFn", null),
        ("auxiliaryCallbacks", auxiliary),
        ("reportFlag", report_flag),
    ] {
        let key = context.string_rooted(name);
        install_members(
            context,
            capture_state,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let capture_state = context.retain(capture_state)?;
    node_state(context).borrow_mut().process.capture_state = Some(capture_state);
    Ok(())
}

/// `uptime`, the exit surface and the standard streams.
fn install_exit_and_streams(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let function = context.host_function(crate::host::shared_vm::operation!("uptime"))?;
    install(context, process, "uptime", function)?;
    install_exit_code(context, process)?;
    super::process_fatal_exception_route::install(context, process)?;
    super::report_configuration_shared_vm::install(context, process)?;
    let exit = context.host_function(crate::host::shared_vm::operation!("processExit"))?;
    install(context, process, "exit", exit)?;
    let really_exit = context.host_function(crate::host::shared_vm::operation!("reallyExit"))?;
    install(context, process, "reallyExit", really_exit)?;
    let stdout = create_stream(context, STDOUT_FD)?;
    install(context, process, "stdout", stdout)?;
    crate::modules::process_stdin_shared_vm::install(context, process)?;
    let stderr = create_stream(context, STDERR_FD)?;
    install(context, process, "stderr", stderr)?;
    let event_count = context.number(0.0);
    install(context, process, "_eventsCount", event_count)?;
    Ok(())
}

/// The native methods, each under the property and function name Node reports.
fn install_methods(context: &mut NativeContext<'_>, process: RootId) -> Result<(), RootedError> {
    install_cwd_methods(context, process)?;
    install_identity_queries(context, process)?;
    install_umask_dlopen_and_getgroups(context, process)?;
    #[cfg(unix)]
    install_identity_changes(context, process)?;
    Ok(())
}

/// `nextTick`, `cwd` and `chdir`.
fn install_cwd_methods(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    // Property, native operation and the function name Node reports.
    for (name, operation, function_name) in [
        (
            "nextTick",
            crate::host::shared_vm::marked_operation!("nextTick"),
            "nextTick",
        ),
        (
            "cwd",
            crate::host::shared_vm::marked_operation!("processCwd"),
            "wrappedCwd",
        ),
        (
            "chdir",
            crate::host::shared_vm::marked_operation!("processChdir"),
            "wrappedChdir",
        ),
    ] {
        let function = context.host_function_named(operation.id(), function_name)?;
        install(context, process, name, function)?;
    }
    Ok(())
}

/// The user and group ids a process reads.
fn install_identity_queries(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "getuid",
            crate::host::shared_vm::marked_operation!("processGetuid"),
        ),
        (
            "geteuid",
            crate::host::shared_vm::marked_operation!("processGeteuid"),
        ),
        (
            "getgid",
            crate::host::shared_vm::marked_operation!("processGetgid"),
        ),
        (
            "getegid",
            crate::host::shared_vm::marked_operation!("processGetegid"),
        ),
    ] {
        let function = context.host_function_named(operation.id(), name)?;
        install(context, process, name, function)?;
    }
    Ok(())
}

/// `umask`, `dlopen` and, where the platform has groups, `getgroups`.
fn install_umask_dlopen_and_getgroups(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    for (name, operation, function_name) in [
        (
            "umask",
            crate::host::shared_vm::marked_operation!("processUmask"),
            "wrappedUmask",
        ),
        (
            "dlopen",
            crate::host::shared_vm::marked_operation!("processDlopen"),
            "dlopen",
        ),
    ] {
        let function = context.host_function_named(operation.id(), function_name)?;
        install(context, process, name, function)?;
    }
    #[cfg(unix)]
    {
        let function =
            context.host_function(crate::host::shared_vm::operation!("processGetgroups"))?;
        let key = context.string_rooted("name");
        let name = context.string_rooted("getgroups");
        install_members(
            context,
            function,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[name],
        )?;
        install(context, process, "getgroups", function)?;
    }
    Ok(())
}

/// The user and group ids a process may change.
#[cfg(unix)]
fn install_identity_changes(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "setuid",
            crate::host::shared_vm::marked_operation!("processSetuid"),
        ),
        (
            "seteuid",
            crate::host::shared_vm::marked_operation!("processSeteuid"),
        ),
        (
            "setgid",
            crate::host::shared_vm::marked_operation!("processSetgid"),
        ),
        (
            "setegid",
            crate::host::shared_vm::marked_operation!("processSetegid"),
        ),
        (
            "setgroups",
            crate::host::shared_vm::marked_operation!("processSetgroups"),
        ),
        (
            "initgroups",
            crate::host::shared_vm::marked_operation!("processInitgroups"),
        ),
    ] {
        let function = context.host_function(operation.id())?;
        install(context, process, name, function)?;
    }
    Ok(())
}

/// The signal, debugging, binding and capture-callback methods.
fn install_control_methods(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let kill = context.host_function(crate::host::shared_vm::operation!("processKillNative"))?;
    install(context, process, "_kill", kill)?;
    #[cfg(target_os = "linux")]
    {
        let signals =
            super::os_shared_vm::signal_constants(context, super::process_signals_state::SIGNALS)?;
        let data = context.array_rooted(&[process, signals])?;
        let operation = crate::host::shared_vm::operation!("processKill");
        let kill = context.host_function_named_with_data(operation, "kill", data)?;
        install(context, process, "kill", kill)?;
    }

    let raw_debug = context.host_function(crate::host::shared_vm::operation!("processRawDebug"))?;
    install(context, process, "_rawDebug", raw_debug)?;
    install_binding_and_capture_methods(context, process)?;
    let active_handles = context.host_function(crate::host::shared_vm::operation!(
        "processGetActiveHandles"
    ))?;
    install(context, process, "_getActiveHandles", active_handles)?;
    Ok(())
}

/// `binding` and the uncaught-exception capture callbacks, each a constructor.
fn install_binding_and_capture_methods(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "binding",
            crate::host::shared_vm::marked_operation!("processBinding"),
        ),
        (
            "setUncaughtExceptionCaptureCallback",
            crate::host::shared_vm::marked_operation!("processSetUncaughtExceptionCaptureCallback"),
        ),
        (
            "hasUncaughtExceptionCaptureCallback",
            crate::host::shared_vm::marked_operation!("processHasUncaughtExceptionCaptureCallback"),
        ),
        (
            "addUncaughtExceptionCaptureCallback",
            crate::host::shared_vm::marked_operation!("processAddUncaughtExceptionCaptureCallback"),
        ),
    ] {
        let function = context.host_constructor_named(operation.id(), name)?;
        install(context, process, name, function)?;
    }
    Ok(())
}

/// The flags `node -e`/`-p` evaluate: the last `-e`, `--eval`, `-p`, `--print`, `-pe` or `-ep`.
const EVAL_FLAGS: &[&str] = &["-e", "--eval", "-p", "--print", "-pe", "-ep"];

/// The source a run evaluates (`process._eval`): the argument after its last eval flag.
fn eval_source(exec_argv: &[String]) -> Option<&str> {
    let pairs = exec_argv.iter().zip(exec_argv.iter().skip(1));
    pairs
        .rev()
        .find(|(flag, _)| EVAL_FLAGS.contains(&flag.as_str()))
        .map(|(_, source)| source.as_str())
}

/// The run's title: `--title=` among its execution arguments, else a nonempty `--title` option.
fn cli_title(
    exec_argv: &[String],
    options: &crate::modules::cli_options::CliOptions,
) -> Option<String> {
    let argument = exec_argv
        .iter()
        .find_map(|argument| argument.strip_prefix("--title="));
    let option = || {
        options
            .string_value("--title")
            .filter(|title| !title.is_empty())
    };
    argument.or_else(option).map(str::to_owned)
}

/// `_exiting`, `domain`, and what the command line says: `_eval` and `title`.
fn install_run_state(context: &mut NativeContext<'_>, process: RootId) -> Result<(), RootedError> {
    let exiting = context.boolean(false);
    install(context, process, "_exiting", exiting)?;
    // The active domain (`node:domain`), none until one is entered.
    let null = context.null();
    install(context, process, "domain", null)?;
    let shared_state = node_state(context);
    let (eval, title) = {
        let state = shared_state.borrow();
        (
            eval_source(&state.exec_argv).map(str::to_owned),
            cli_title(&state.exec_argv, &state.config.cli),
        )
    };
    if let Some(eval) = eval {
        set_text(context, process, "_eval", &eval)?;
    }
    if let Some(title) = title {
        let global = context.global_root()?;
        let key = context.string_rooted("__quench_cli_title");
        let value = context.string_rooted(&title);
        if !context.set_property_rooted(global, key, value, global)? {
            return Err(RootedError::host("cannot install CLI process title"));
        }
        set_text(context, process, "title", &title)?;
    }
    Ok(())
}

/// `env`, `loadEnvFile`, identity, `version`, the tag, `config`, `features` and `versions`.
fn install_environment(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    // Copied from the OS environment on the first read of `process.env`: most runs never read
    // it, and every variable costs a key and a string.
    let initializer =
        context.host_function(crate::host::shared_vm::operation!("processEnvInitialize"))?;
    context.define_lazy_data_properties_rooted(process, &["env"], true, initializer)?;
    let load_env_file =
        context.host_function(crate::host::shared_vm::operation!("processLoadEnvFile"))?;
    install(context, process, "loadEnvFile", load_env_file)?;
    install_identity(context, process)?;
    let version = format!("v{}", process_state::NODE_VERSION);
    let version = context.string_rooted(&version);
    let key = context.string_rooted("version");
    install_members(
        context,
        process,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
        &[version],
    )?;
    let global = context.global_root()?;
    let symbol_key = context.string_rooted("Symbol");
    let symbol = context.get_property_rooted(global, symbol_key)?;
    let tag_key = context.string_rooted("toStringTag");
    let tag = context.get_property_rooted(symbol, tag_key)?;
    let process_tag = context.string_rooted("process");
    if !context.set_property_rooted(process, tag, process_tag, process)? {
        return Err(RootedError::host("cannot set process toStringTag"));
    }
    context.scoped(|context| install_config(context, process))?;
    context.scoped(|context| {
        install_facts(context, process, "features", process_state::feature_facts())
    })?;
    context.scoped(|context| install_versions(context, process))?;
    Ok(())
}

/// Makes `process` the realm's: `global`, the `process` global and the host's record.
fn publish(context: &mut NativeContext<'_>, process: RootId) -> Result<(), RootedError> {
    let global = context.global_root()?;
    install(context, global, "global", global)?;
    define_global_process(context, global, process)?;
    let retained = context.retain(process)?;
    let previous = node_state(context)
        .borrow_mut()
        .process
        .module
        .replace(retained);
    if let Some(previous) = previous {
        context.release_root(previous);
    }
    Ok(())
}

#[cfg(test)]
#[path = "process/shared_vm_tests.rs"]
mod tests;
