//! Spawning through the prototype: the child's options are validated and linked to the backend,
//! the spawn is started, and its lifecycle and diagnostics are reported.
use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;
use crate::modules::child_process_stdio_shared_vm::Specification;

/// normalizeSpawnArguments emits DEP0190 once across sync and async calls.
pub(crate) fn shell_args_warning(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let arguments = args.first().copied().unwrap_or(undefined);
    let key = context.string_rooted("length");
    let length = context.get_property_rooted(arguments, key)?;
    if !context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .is_some_and(|length| length > 0.0)
    {
        return Ok(undefined);
    }
    let shared = node_state(context);
    if shared.borrow().child_process_shell_args_warning_emitted {
        return Ok(undefined);
    }
    let global = context.global_root()?;
    let key = context.string_rooted("process");
    let process = context.get_property_rooted(global, key)?;
    let key = context.string_rooted("emitWarning");
    let emit = context.get_property_rooted(process, key)?;
    let message = context.string_rooted("Passing args to a child process with shell option true can lead to security vulnerabilities, as the arguments are not escaped, only concatenated.");
    let kind = context.string_rooted("DeprecationWarning");
    let code = context.string_rooted("DEP0190");
    context.call_rooted(emit, process, &[message, kind, code])?;
    shared.borrow_mut().child_process_shell_args_warning_emitted = true;
    Ok(undefined)
}

pub(crate) fn prototype_spawn(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let options = args.first().copied().unwrap_or(undefined);
    require_spawn_options(context, options)?;
    let backend = context.object_rooted()?;
    let stdio = spawn_stdio(context, options, backend)?;
    copy_serialization(context, options, backend)?;
    // Node validates the native envPairs argument before requiring `file`.
    // ChildProcess users that pass an invalid envPairs value should therefore
    // see the envPairs type error even when the file option is also absent.
    let pairs = spawn_env_pairs(context, options)?;
    let file = spawn_file(context, options, receiver)?;
    let spawnargs = spawn_argv(context, options, receiver)?;
    let values = string_array(context, spawnargs)?;
    let tail = spawn_tail(context, &values)?;
    link_spawn_backend(context, options, backend, &values, pairs)?;
    publish_spawn_diagnostic(context, "start", receiver, options, None)?;
    let parts = SpawnParts {
        receiver,
        options,
        file,
        tail,
        backend,
    };
    start_spawn(context, parts, stdio)
}

/// The receiver, options, executable, tail arguments and backend of one prototype spawn.
#[derive(Clone, Copy)]
struct SpawnParts {
    receiver: RootId,
    options: RootId,
    file: RootId,
    tail: RootId,
    backend: RootId,
}

/// Starts the spawn and runs the started child's lifecycle. A failed start reports its error; a
/// lifecycle that fails cleans up the started child.
fn start_spawn(
    context: &mut NativeContext<'_>,
    parts: SpawnParts,
    stdio: Vec<Specification>,
) -> Result<RootId, RootedError> {
    let SpawnParts {
        receiver,
        options,
        file,
        tail,
        backend,
    } = parts;
    let started = spawn_child_with_stdio(context, &[file, tail, backend], stdio)?;
    let errno = property(context, started, "errorNumber")?;
    let failed = context.rooted_value(errno).is_some_and(|v| !v.is_null());
    let lifecycle = context.host_function_data()?;
    let completion = run_spawn_lifecycle(
        context,
        lifecycle,
        receiver,
        &[file, tail, started, backend],
        errno,
        failed,
    );
    if completion.is_err() {
        cleanup_failed_initialization(context, started);
    }
    if failed {
        report_failed_spawn(context, receiver, options, file, started)?;
    } else if completion.is_ok() {
        publish_spawn_diagnostic(context, "end", receiver, options, None)?;
    }
    completion
}

/// Runs the started child's lifecycle, which the existing initializer owns (real stream
/// construction, register_child, output/exit/close dispatch, timeout and abort hooks, stream-close
/// accounting). Its completion is the errno when the start failed, else zero.
fn run_spawn_lifecycle(
    context: &mut NativeContext<'_>,
    lifecycle: RootId,
    receiver: RootId,
    args: &[RootId],
    errno: RootId,
    failed: bool,
) -> Result<RootId, RootedError> {
    context.call_rooted(lifecycle, receiver, args)?;
    Ok(if failed { errno } else { context.number(0.0) })
}

/// The backend's stdio: the options' `stdio` is recorded on the backend, then normalized.
fn spawn_stdio(
    context: &mut NativeContext<'_>,
    options: RootId,
    backend: RootId,
) -> Result<Vec<Specification>, RootedError> {
    let stdio_value = property(context, options, "stdio")?;
    set_checked(context, backend, "stdio", stdio_value, CHILD_RESULT_OWNER)?;
    crate::modules::child_process_stdio_shared_vm::normalize(context, Some(backend))
}

/// The options of a prototype spawn must be a plain object.
fn require_spawn_options(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    if !context.is_object_rooted(options)?
        || context.is_array_rooted(options)?
        || context.is_callable_rooted(options)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, options, "options", "object",
        )?);
    }
    Ok(())
}

fn copy_serialization(
    context: &mut NativeContext<'_>,
    options: RootId,
    backend: RootId,
) -> Result<(), RootedError> {
    let serialization = property(context, options, "serialization")?;
    crate::modules::child_process_options_shared_vm::validate_serialization(
        context,
        serialization,
    )?;
    set_checked(
        context,
        backend,
        "serialization",
        serialization,
        CHILD_RESULT_OWNER,
    )
}

/// The `envPairs` of the options: undefined or an array.
fn spawn_env_pairs(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let pairs = property(context, options, "envPairs")?;
    if !is_undefined_root(context, pairs) && !context.is_array_rooted(pairs)? {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                context,
                pairs,
                "options.envPairs",
                "an instance of Array",
            )?,
        );
    }
    Ok(pairs)
}

/// The executable of the options, a string, which the spawn records on the receiver.
fn spawn_file(
    context: &mut NativeContext<'_>,
    options: RootId,
    receiver: RootId,
) -> Result<RootId, RootedError> {
    let file = property(context, options, "file")?;
    if context.string_text(file)?.is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            file,
            "options.file",
            "string",
        )?);
    }
    set_checked(context, receiver, "spawnfile", file, CHILD_RESULT_OWNER)?;
    Ok(file)
}

/// The argument array of the options (an empty array when absent), which the spawn records on
/// the receiver.
fn spawn_argv(
    context: &mut NativeContext<'_>,
    options: RootId,
    receiver: RootId,
) -> Result<RootId, RootedError> {
    let argv = property(context, options, "args")?;
    let spawnargs = if is_undefined_root(context, argv) {
        context.array_rooted(&[])?
    } else {
        if !context.is_array_rooted(argv)? {
            return Err(
                crate::modules::util_shared_vm::argument_type_error_with_expected(
                    context,
                    argv,
                    "options.args",
                    "an instance of Array",
                )?,
            );
        }
        argv
    };
    set_checked(
        context,
        receiver,
        "spawnargs",
        spawnargs,
        CHILD_RESULT_OWNER,
    )?;
    Ok(spawnargs)
}

/// The arguments after the executable: the SDK's `args` includes argv[0], which is not passed.
fn spawn_tail(context: &mut NativeContext<'_>, values: &[String]) -> Result<RootId, RootedError> {
    // Command's executable is options.file; SDK options.args includes argv[0].
    // Preserve the original argv array identity on the child.
    let tail = values
        .iter()
        .skip(1)
        .map(|s| context.string_rooted(s))
        .collect::<Vec<_>>();
    context.array_rooted(&tail)
}

/// Links the backend to the normalized options: their snapshot, the argv0 and the environment.
fn link_spawn_backend(
    context: &mut NativeContext<'_>,
    options: RootId,
    backend: RootId,
    values: &[String],
    pairs: RootId,
) -> Result<(), RootedError> {
    // Snapshot normalized data so backend adaptation cannot mutate SDK options.
    for name in [
        "cwd",
        "uid",
        "gid",
        "detached",
        "windowsHide",
        "windowsVerbatimArguments",
        "signal",
        "timeout",
        "killSignal",
        "env",
    ] {
        let value = property(context, options, name)?;
        set_checked(context, backend, name, value, CHILD_RESULT_OWNER)?;
    }
    if let Some(argv0) = values.first() {
        let argv0 = context.string_rooted(argv0);
        set_checked(context, backend, "argv0", argv0, CHILD_RESULT_OWNER)?;
    }
    if !is_undefined_root(context, pairs) {
        set_spawn_env(context, backend, pairs)?;
    }
    Ok(())
}

/// Sets the backend's `env` from the `envPairs`, on a null-prototype object.
fn set_spawn_env(
    context: &mut NativeContext<'_>,
    backend: RootId,
    pairs: RootId,
) -> Result<(), RootedError> {
    let env = context.object_rooted()?;
    // Null prototype prevents __proto__ keys changing environment semantics.
    let null = context.null();
    context.set_prototype_rooted(env, null)?;
    for pair in string_array(context, pairs)? {
        // Windows '=C:=...' entries require splitting after the initial '='.
        let offset = usize::from(pair.starts_with('='));
        if let Some(index) = pair[offset..].find('=').map(|i| i + offset) {
            let key = context.string_rooted(&pair[..index]);
            let value = context.string_rooted(&pair[index + 1..]);
            define_data(context, env, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)?;
        }
    }
    set_checked(context, backend, "env", env, CHILD_RESULT_OWNER)
}

/// Reports a spawn that failed to start: its `error` diagnostic.
fn report_failed_spawn(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    options: RootId,
    file: RootId,
    started: RootId,
) -> Result<(), RootedError> {
    let code = property(context, started, "errorCode")?;
    let code_text = context.to_string(code)?;
    let file_text = context.to_string(file)?;
    let error = context.error_rooted(&format!("spawn {file_text} {code_text}"))?;
    set_checked(context, error, "code", code, CHILD_RESULT_OWNER)?;
    publish_spawn_diagnostic(context, "error", receiver, options, Some(error))
}

fn publish_spawn_diagnostic(
    context: &mut NativeContext<'_>,
    event: &str,
    child: RootId,
    options: RootId,
    error: Option<RootId>,
) -> Result<(), RootedError> {
    let message = context.object_rooted()?;
    for (name, value) in [
        ("process", Some(child)),
        ("options", Some(options)),
        ("error", error),
    ] {
        if let Some(value) = value {
            let key = context.string_rooted(name);
            define_data(context, message, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)?;
        }
    }
    crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        &format!("tracing:child_process.spawn:{event}"),
        message,
    )
}

/// The backend waiter owns the actual Child; cancellation cannot target a reused pid.
/// Drop real pipe/IPC owners and retained receiver roots even after partial register.
fn cleanup_failed_initialization(context: &mut NativeContext<'_>, started: RootId) {
    let id = property(context, started, "id")
        .ok()
        .and_then(|root| context.rooted_value(root).and_then(|v| v.as_number()))
        .map(|v| v as u64);
    let process = id.and_then(|id| node_state(context).borrow_mut().child_processes.remove(&id));
    if let Some(process) = process {
        let _ = process.cancel.cancel();
        for root in [
            process.child,
            process.stdout,
            process.stderr,
            process.stdin_stream,
        ]
        .into_iter()
        .flatten()
        {
            context.release_root(root);
        }
        // Dropping process closes native pipes and IPC transport.
    }
}
