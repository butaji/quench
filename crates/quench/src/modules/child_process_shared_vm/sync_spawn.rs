//! Synchronous spawn: the options a child runs under, its launch, and the collection of its
//! output into the result object.
use super::sync_result::{make_result, project_sync_output};
use super::*;
use crate::modules::child_process_class_shared_vm::{STDERR, STDOUT};
use crate::modules::child_process_options_shared_vm::Identity;
use crate::modules::child_process_stdio_shared_vm::Specification;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// The argument position of the synchronous spawn's options.
const SYNC_SPAWN_OPTIONS_ARG: usize = 2;

/// The bounds, input and stdio a synchronous child runs under, as its options set them.
struct SyncRun {
    command: String,
    max_buffer: f64,
    timeout: Option<Duration>,
    input: Vec<u8>,
    #[cfg(unix)]
    kill_signal: i32,
    stdio: Vec<Specification>,
}

pub(crate) fn spawn_sync(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(command_arg) = args.first().copied() else {
        let error = context.type_error_rooted("The \"file\" argument must be of type string")?;
        return Err(context.throw(error));
    };
    let command = crate::modules::child_process_options_shared_vm::file_text(context, command_arg)?;
    let arguments = sync_arguments(context, args)?;
    let options = args
        .get(SYNC_SPAWN_OPTIONS_ARG)
        .copied()
        .filter(|root| !is_nullish(context, *root));
    let cwd = options
        .map(|root| property_cwd(context, root))
        .transpose()?
        .flatten();
    let run = read_sync_run(context, command, options)?;
    let mut process = Command::new(&run.command);
    configure_sync_process(context, &mut process, options, &arguments, &run.stdio)?;
    let identity = Identity::from_options(context, options)?;
    let output = launch_sync(context, &run, &mut process, cwd.as_deref(), identity)?;
    #[cfg(unix)]
    set_spawn_error_details(context, output, &run.command, command_arg, &arguments)?;
    project_sync_output(context, output, options)?;
    Ok(output)
}

/// The arguments of a synchronous spawn: none when the argument is absent or nullish.
fn sync_arguments(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<Vec<String>, RootedError> {
    Ok(args
        .get(1)
        .copied()
        .filter(|root| !is_nullish(context, *root))
        .map(|root| string_array(context, root))
        .transpose()?
        .unwrap_or_default())
}

/// Reads the bounds, input, kill signal and stdio a synchronous child runs under.
fn read_sync_run(
    context: &mut NativeContext<'_>,
    command: String,
    options: Option<RootId>,
) -> Result<SyncRun, RootedError> {
    let max_buffer = sync_max_buffer(context, options)?;
    let timeout = sync_timeout(context, options)?;
    let input = sync_input(context, options)?;
    #[cfg(unix)]
    let kill_signal = sync_kill_signal(context, options)?;
    let stdio = crate::modules::child_process_stdio_shared_vm::normalize_sync(context, options)?;
    Ok(SyncRun {
        command,
        max_buffer,
        timeout,
        input,
        #[cfg(unix)]
        kill_signal,
        stdio,
    })
}

/// The output buffer limit: the default when absent, else the validated limit, where an
/// accepted null is the unlimited sentinel zero.
fn sync_max_buffer(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
) -> Result<f64, RootedError> {
    let Some(options) = options else {
        return Ok(crate::modules::child_process_exec_shared_vm::DEFAULT_MAX_BUFFER);
    };
    let value = property(context, options, "maxBuffer")?;
    if is_undefined_root(context, value) {
        return Ok(crate::modules::child_process_exec_shared_vm::DEFAULT_MAX_BUFFER);
    }
    crate::modules::child_process_exec_shared_vm::validate_limit(
        context,
        value,
        "options.maxBuffer",
        false,
    )?;
    Ok(context
        .rooted_value(value)
        .and_then(quench_runtime::Value::as_number)
        // Node's synchronous binding treats an accepted null limit
        // as zero, its unlimited-buffer sentinel.
        .unwrap_or(0.0))
}

/// Sets the child's argv0, arguments, stdio and environment from the spawn's options.
fn configure_sync_process(
    context: &mut NativeContext<'_>,
    process: &mut Command,
    options: Option<RootId>,
    arguments: &[String],
    stdio: &[Specification],
) -> Result<(), RootedError> {
    let argv0 = options
        .map(|root| property_string(context, root, "argv0"))
        .transpose()?
        .flatten();
    set_command_arg0(process, argv0.as_deref());
    process.args(arguments);
    process.stdin(stdio_os(&stdio[0])?);
    process.stdout(stdio_os(&stdio[STDOUT])?);
    process.stderr(stdio_os(&stdio[STDERR])?);
    let env = options
        .map(|root| property(context, root, "env"))
        .transpose()?;
    if let Some(env) = env.filter(|root| context.is_object_rooted(*root).unwrap_or(false)) {
        crate::modules::child_process_env_shared_vm::configure(context, process, env)?;
    }
    Ok(())
}

fn stdio_os(stdio: &Specification) -> Result<std::process::Stdio, RootedError> {
    stdio
        .os()
        .map_err(|error| RootedError::host(error.to_string()))
}

/// Launches the child under its working directory and identity. A launch failure is the
/// spawn's error result; a launched child is collected.
fn launch_sync(
    context: &mut NativeContext<'_>,
    run: &SyncRun,
    process: &mut Command,
    cwd: Option<&str>,
    identity: Identity,
) -> Result<RootId, RootedError> {
    match child_cwd(context, process, cwd).and_then(|_| {
        identity.configure(process);
        process.spawn()
    }) {
        Ok(child) => run_sync_child(context, run, child),
        Err(error) => {
            let code = spawn_error_code(error.raw_os_error());
            make_result(
                context,
                None,
                None,
                None,
                None,
                None,
                Some((
                    error.raw_os_error(),
                    code.as_str(),
                    format!("spawnSync {} {code}", run.command),
                )),
            )
        }
    }
}

/// Collects a launched child's output into its result; a collection failure keeps the pid.
fn run_sync_child(
    context: &mut NativeContext<'_>,
    run: &SyncRun,
    child: std::process::Child,
) -> Result<RootId, RootedError> {
    let pid = child.id();
    match collect_output(run, child) {
        Ok((output, error)) => {
            let code = error.map(|errno| {
                crate::modules::util_system_error_shared_vm::system_error_name(-f64::from(errno))
            });
            make_result(
                context,
                Some(pid),
                output.status.code(),
                signal_name(&output.status),
                run.stdio[STDOUT]
                    .piped()
                    .then_some(output.stdout.as_slice()),
                run.stdio[STDERR]
                    .piped()
                    .then_some(output.stderr.as_slice()),
                code.as_deref()
                    .map(|code| (error, code, format!("spawnSync {} {code}", run.command))),
            )
        }
        Err(error) => collection_failure_result(context, run, pid, error),
    }
}

/// The result of a child whose output could not be collected: its pid, no status, its error.
fn collection_failure_result(
    context: &mut NativeContext<'_>,
    run: &SyncRun,
    pid: u32,
    error: std::io::Error,
) -> Result<RootId, RootedError> {
    let code = spawn_error_code(error.raw_os_error());
    make_result(
        context,
        Some(pid),
        None,
        None,
        run.stdio[STDOUT].piped().then_some(&[]),
        run.stdio[STDERR].piped().then_some(&[]),
        Some((
            error.raw_os_error(),
            code.as_str(),
            format!("spawnSync {} {code}", run.command),
        )),
    )
}

/// Waits for the child within its bounds, feeding its input and killing it on the timeout.
#[cfg(unix)]
fn collect_output(
    run: &SyncRun,
    child: std::process::Child,
) -> std::io::Result<(std::process::Output, Option<i32>)> {
    crate::modules::child_process_sync::collect(
        child,
        run.max_buffer,
        run.timeout,
        run.kill_signal,
        &run.input,
    )
    .map(|result| (result.output, result.error))
}

#[cfg(not(unix))]
fn collect_output(
    run: &SyncRun,
    child: std::process::Child,
) -> std::io::Result<(std::process::Output, Option<i32>)> {
    let _ = (run.max_buffer, run.timeout, &run.input);
    child.wait_with_output().map(|output| (output, None::<i32>))
}

/// The error a failed synchronous child carries: its syscall, path and arguments.
#[cfg(unix)]
fn set_spawn_error_details(
    context: &mut NativeContext<'_>,
    output: RootId,
    command: &str,
    command_arg: RootId,
    arguments: &[String],
) -> Result<(), RootedError> {
    let error = property(context, output, "error")?;
    if is_nullish(context, error) {
        return Ok(());
    }
    set_checked_string(
        context,
        error,
        "syscall",
        &format!("spawnSync {command}"),
        CHILD_RESULT_OWNER,
    )?;
    set_checked(context, error, "path", command_arg, CHILD_RESULT_OWNER)?;
    let values = arguments
        .iter()
        .map(|argument| context.string_rooted(argument))
        .collect::<Vec<_>>();
    let spawnargs = context.array_rooted(&values)?;
    set_checked(context, error, "spawnargs", spawnargs, CHILD_RESULT_OWNER)
}

pub(super) fn set_command_arg0(command: &mut Command, arg0: Option<&str>) {
    #[cfg(unix)]
    if let Some(arg0) = arg0 {
        use std::os::unix::process::CommandExt;
        command.arg0(arg0);
    }
    #[cfg(not(unix))]
    let _ = (command, arg0);
}

fn sync_timeout(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
) -> Result<Option<Duration>, RootedError> {
    let Some(options) = options else {
        return Ok(None);
    };
    let value = property(context, options, "timeout")?;
    crate::modules::child_process_exec_shared_vm::validate_limit(context, value, "timeout", true)?;
    Ok(context
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|value| *value > 0.0)
        .map(|value| Duration::from_millis(value as u64)))
}

fn sync_input(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
) -> Result<Vec<u8>, RootedError> {
    let Some(options) = options else {
        return Ok(Vec::new());
    };
    let value = property(context, options, "input")?;
    if is_nullish(context, value) {
        return Ok(Vec::new());
    }
    if context.string_code_units(value)?.is_some() {
        let encoding = property(context, options, "encoding")?;
        let encoding = context.truthy_rooted(encoding)?.then_some(encoding);
        return crate::modules::buffer_shared_vm::encode_bytes(context, value, encoding);
    }
    if let Some(bytes) = context.view_bytes_rooted(value) {
        return Ok(bytes);
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            context,
            value,
            "options.stdio[0]",
            "of type string or an instance of Buffer, TypedArray, or DataView",
        )?,
    )
}

/// The signal a synchronous child is killed with: `SIGTERM` when absent, else the named or
/// numbered signal the option gives.
#[cfg(unix)]
pub(crate) fn sync_kill_signal(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
) -> Result<i32, RootedError> {
    let Some(options) = options else {
        return Ok(libc::SIGTERM);
    };
    let value = property(context, options, "killSignal")?;
    if is_nullish(context, value) {
        return Ok(libc::SIGTERM);
    }
    let name = context.string_text(value)?;
    let number = context
        .rooted_value(value)
        .and_then(|value| value.as_number());
    if name.is_none() && number.is_none() {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                context,
                value,
                "options.killSignal",
                "one of type string or number",
            )?,
        );
    }
    #[cfg(target_os = "linux")]
    {
        named_kill_signal(context, value, name, number)
    }
    #[cfg(not(target_os = "linux"))]
    Ok(libc::SIGTERM)
}

/// Resolves a kill signal given by name (case-insensitively) or number on Linux, where the
/// signal table is known; an unknown signal throws.
#[cfg(target_os = "linux")]
fn named_kill_signal(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: Option<String>,
    number: Option<f64>,
) -> Result<i32, RootedError> {
    let name = name.map(|name| name.to_uppercase());
    if let Some(signal) = crate::modules::process_signals_state::SIGNALS
        .iter()
        .find_map(|(candidate, signal)| {
            (name.as_deref() == Some(*candidate) || number == Some(f64::from(*signal)))
                .then_some(*signal)
        })
    {
        return Ok(signal);
    }
    let value = context.to_string(value)?;
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::UNKNOWN_SIGNAL,
        &format!("Unknown signal: {value}"),
    ))
}
