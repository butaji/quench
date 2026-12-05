//! Launching child processes: `spawn`, `spawnSync`, `execSync`, `execFileSync` and `fork`,
//! over the host's spawn operations, and the shell form of a command.
use super::*;

/// The `options` argument of `spawn`, `spawnSync`, `execFileSync` and `fork`.
const LAUNCH_OPTIONS_ARG: usize = 2;

/// `args` as spawn's argument list, or the options when the list is omitted.
fn arguments_and_options(
    c: &mut Context<'_>,
    args: RootId,
    options: RootId,
    strict: bool,
) -> Result<(RootId, RootId), RootedError> {
    if is_nullish(c, args) {
        return Ok((c.array_rooted(&[])?, options));
    }
    if c.is_array_rooted(args)? {
        return Ok((args, options));
    }
    if strict {
        if !c.is_object_rooted(args)? {
            return Err(super::super::util_shared_vm::argument_type_error(
                c, args, "args", "Object",
            )?);
        }
        if !is_undefined(c, options) {
            return Err(super::super::util_shared_vm::argument_type_error(
                c, options, "options", "Object",
            )?);
        }
    }
    Ok((c.array_rooted(&[])?, args))
}

/// The shell `options.shell` names: itself, or the platform's default shell.
fn shell_path(c: &mut Context<'_>, shell: RootId) -> Result<String, RootedError> {
    if let Some(path) = c.string_text(shell)? {
        return Ok(path);
    }
    let process = process(c)?;
    let platform = get(c, process, "platform")?;
    Ok(match c.to_string(platform)?.as_str() {
        "win32" => {
            let env = get(c, process, "env")?;
            let comspec = get(c, env, "comspec")?;
            if c.truthy_rooted(comspec)? {
                c.to_string(comspec)?
            } else {
                WINDOWS_SHELL.to_owned()
            }
        }
        "android" => ANDROID_SHELL.to_owned(),
        _ => POSIX_SHELL.to_owned(),
    })
}

fn is_windows_command_shell(c: &mut Context<'_>, shell: &str) -> Result<bool, RootedError> {
    let process = process(c)?;
    let platform = get(c, process, "platform")?;
    if c.to_string(platform)? != "win32" {
        return Ok(false);
    }
    let name = shell
        .rsplit('\\')
        .next()
        .unwrap_or(shell)
        .to_ascii_lowercase();
    Ok(name == "cmd" || name == "cmd.exe")
}

/// The file and arguments a shell runs `file args...` with.
fn through_shell(
    c: &mut Context<'_>,
    file: RootId,
    args: RootId,
    options: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let shell = get(c, options, "shell")?;
    let shell = shell_path(c, shell)?;
    let file = c.to_string(file)?;
    let words = c.array_like_values_rooted(args)?;
    let mut parts = Vec::with_capacity(words.len());
    for word in &words {
        parts.push(c.to_string(*word)?);
    }
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessShellArgsWarning"),
        &[args],
    )?;
    let windows = is_windows_command_shell(c, &shell)?;
    let arguments = if windows {
        windows_shell_arguments(c, options, &file, &parts)?
    } else {
        posix_shell_arguments(file, parts)
    };
    let arguments = arguments
        .iter()
        .map(|text| c.string_rooted(text))
        .collect::<Vec<_>>();
    let arguments = c.array_rooted(&arguments)?;
    Ok((c.string_rooted(&shell), arguments))
}

/// `cmd.exe`'s arguments: `/d /s /c` and the command line, which runs verbatim.
fn windows_shell_arguments(
    c: &mut Context<'_>,
    options: RootId,
    file: &str,
    parts: &[String],
) -> Result<Vec<String>, RootedError> {
    let command = if parts.is_empty() {
        format!("\"{file}\"")
    } else {
        format!("\"{file}\" {}", parts.join(" "))
    };
    let yes = c.boolean(true);
    put(c, options, "windowsVerbatimArguments", yes)?;
    Ok(["/d", "/s", "/c"]
        .iter()
        .map(|flag| (*flag).to_owned())
        .chain(std::iter::once(command))
        .collect())
}

/// A POSIX shell's arguments: `-c` and the command line made of `file` and its words.
fn posix_shell_arguments(file: String, parts: Vec<String>) -> Vec<String> {
    let mut command = vec![file];
    command.extend(parts);
    vec!["-c".to_owned(), command.join(" ")]
}

/// `spawn(file, args, options)`.
pub(crate) fn spawn(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let native = c.host_function_data()?;
    let file = arg(c, args, 0);
    let file = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessValidateFile"),
        &[file],
    )?;
    let (arguments, options) = {
        let (list, options) = (arg(c, args, 1), arg(c, args, LAUNCH_OPTIONS_ARG));
        arguments_and_options(c, list, options, true)?
    };
    let no = c.boolean(false);
    let options = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessPrepareOptions"),
        &[options, no],
    )?;
    let undefined = c.undefined();
    if c.is_object_rooted(options)? && {
        let shell = get(c, options, "shell")?;
        c.truthy_rooted(shell)?
    } {
        let (shell, shell_args) = through_shell(c, file, arguments, options)?;
        return c.call_rooted(native, undefined, &[shell, shell_args, options]);
    }
    c.call_rooted(native, undefined, &[file, arguments, options])
}

/// `spawnSync(file, args, options)`.
pub(crate) fn spawn_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let native = c.host_function_data()?;
    let command = arg(c, args, 0);
    let command = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessValidateFile"),
        &[command],
    )?;
    let (arguments, options) = {
        let (list, options) = (arg(c, args, 1), arg(c, args, LAUNCH_OPTIONS_ARG));
        arguments_and_options(c, list, options, false)?
    };
    check_null_free_arguments(c, arguments)?;
    let options = sync_options(c, options)?;
    let shell = get(c, options, "shell")?;
    let (file, arguments) = if c.truthy_rooted(shell)? {
        through_shell(c, command, arguments, options)?
    } else {
        (command, arguments)
    };
    let undefined = c.undefined();
    c.call_rooted(native, undefined, &[file, arguments, options])
}

/// Each spawn argument must be a string without a null byte.
fn check_null_free_arguments(c: &mut Context<'_>, arguments: RootId) -> Done {
    for (index, word) in c
        .array_like_values_rooted(arguments)?
        .into_iter()
        .enumerate()
    {
        if c.string_text(word)?.is_some_and(|text| text.contains('\0')) {
            return Err(super::super::node_errors_shared_vm::throw_coded_type_error(
                c,
                crate::modules::codes::INVALID_ARG_VALUE,
                &format!("The argument 'args[{index}]' must be a string without null bytes."),
            ));
        }
    }
    Ok(())
}

/// `spawnSync`'s options: the host-prepared options, or an empty object, with the
/// `windowsHide` and `windowsVerbatimArguments` defaults filled in.
fn sync_options(c: &mut Context<'_>, options: RootId) -> Outcome {
    let yes = c.boolean(true);
    let options = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessPrepareOptions"),
        &[options, yes],
    )?;
    let options = if is_undefined(c, options) {
        c.null_object_rooted()?
    } else {
        options
    };
    for name in ["windowsHide", "windowsVerbatimArguments"] {
        let value = get(c, options, name)?;
        if is_undefined(c, value) {
            let no = c.boolean(false);
            put(c, options, name, no)?;
        }
    }
    Ok(options)
}

/// `execSync`/`execFileSync`: spawnSync's output, or its failure as a thrown error.
fn synchronous(
    c: &mut Context<'_>,
    command: RootId,
    args: RootId,
    options: RootId,
    shell: bool,
) -> Outcome {
    let spawn_sync = capture(c, 0)?;
    let use_shell = c.boolean(shell);
    let options = invoke(
        c,
        crate::host::shared_vm::operation!("childProcessSyncOptions"),
        &[options, use_shell],
    )?;
    let undefined = c.undefined();
    let result = c.call_rooted(spawn_sync, undefined, &[command, args, options])?;
    let stdout = get(c, result, "stdout")?;
    let stderr = get(c, result, "stderr")?;
    let error = get(c, result, "error")?;
    let status = get(c, result, "status")?;
    let succeeded = c.rooted_value(status).and_then(|value| value.as_number()) == Some(0.0);
    if !c.truthy_rooted(error)? && succeeded {
        return Ok(stdout);
    }
    let error = if c.truthy_rooted(error)? {
        error
    } else {
        let command = c.to_string(command)?;
        c.error_rooted(&format!("Command failed: {command}"))?
    };
    put(c, error, "status", status)?;
    let signal = get(c, result, "signal")?;
    put(c, error, "signal", signal)?;
    put(c, error, "stdout", stdout)?;
    put(c, error, "stderr", stderr)?;
    Err(c.throw(error))
}

pub(crate) fn exec_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (command, options) = (arg(c, args, 0), arg(c, args, 1));
    let empty = c.array_rooted(&[])?;
    synchronous(c, command, empty, options, true)
}

pub(crate) fn exec_file_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (file, mut list, mut options) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, LAUNCH_OPTIONS_ARG),
    );
    if !c.is_array_rooted(list)? {
        options = list;
        list = c.array_rooted(&[])?;
    }
    synchronous(c, file, list, options, false)
}

/// `fork(modulePath, args, options)`: spawn the planned Node child.
pub(crate) fn fork(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let plan = capture(c, 0)?;
    let spawn = capture(c, 1)?;
    let module_path = arg(c, args, 0);
    let list = arg(c, args, 1);
    let list = if is_undefined(c, list) {
        c.array_rooted(&[])?
    } else {
        list
    };
    let options = arg(c, args, LAUNCH_OPTIONS_ARG);
    let undefined = c.undefined();
    let plan = c.call_rooted(plan, undefined, &[module_path, list, options])?;
    let file = get(c, plan, "file")?;
    let arguments = get(c, plan, "args")?;
    let options = get(c, plan, "options")?;
    c.call_rooted(spawn, undefined, &[file, arguments, options])
}
