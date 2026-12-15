//! Fork policy projects the shared spawn path; it never launches a second host.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{get, is_nullish, node_state};
use crate::modules::node_errors_shared_vm::{throw_plain_coded, Plain};
use quench_runtime::{NativeContext, RootId, RootedError};

/// The `options` argument of `fork(modulePath, args, options)`.
const FORK_OPTIONS_ARG: usize = 2;

fn invalid(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    expected: &str,
) -> Result<RootedError, RootedError> {
    super::util_shared_vm::argument_type_error_with_expected(context, value, name, expected)
}
fn null_check(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if context
        .string_text(value)?
        .is_some_and(|value| value.contains('\0'))
    {
        let text = context.to_string(value)?;
        return Err(throw_plain_coded(
            context,
            Plain::TypeError,
            crate::modules::codes::INVALID_ARG_VALUE,
            &format!(
                "The argument '{name}' must be a string without null bytes. Received {}",
                text
            ),
        ));
    }
    Ok(())
}
fn array(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<Vec<RootId>, RootedError> {
    if !context.is_array_rooted(value)? {
        return Err(invalid(context, value, name, "an instance of Array")?);
    }
    let length = get(context, value, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as usize;
    (0..length)
        .map(|index| get(context, value, &index.to_string()))
        .collect()
}

pub(crate) fn plan(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let module_path = args.first().copied().unwrap_or_else(|| context.undefined());
    let module_path = module_file_path(context, module_path)?;
    let (arguments, options) = fork_arguments(context, args)?;
    let options = fork_options(context, options)?;
    let process = fork_process(context)?;
    let file = fork_exec_path(context, options, process)?;
    let mut invocation = fork_exec_argv(context, options, process)?;
    invocation.push(module_path);
    invocation.extend(arguments);
    let arguments = context.array_rooted(&invocation)?;
    let stdio = fork_stdio_option(context, options)?;
    install_members(
        context,
        options,
        &[
            Member::Data(Key::Name("stdio"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[stdio],
    )?;
    let plan = context.object_rooted()?;
    install_members(
        context,
        plan,
        &[
            Member::Data(Key::Name("file"), DataValue::Capture(0)),
            Member::Data(Key::Name("args"), DataValue::Capture(1)),
            Member::Data(Key::Name("options"), DataValue::Capture(2)),
        ],
        Attrs::ENUMERABLE,
        &[file, arguments, options],
    )?;
    Ok(plan)
}

/// `modulePath` as the file a fork runs: a string, the bytes of a Buffer, or a file URL's path.
fn module_file_path(
    context: &mut NativeContext<'_>,
    module_path: RootId,
) -> Result<RootId, RootedError> {
    let is_buffer = |context: &mut NativeContext<'_>| -> Result<bool, RootedError> {
        let is_buffer = context.host_function_data()?;
        let undefined = context.undefined();
        let result = context.call_rooted(is_buffer, undefined, &[module_path])?;
        context.truthy_rooted(result)
    };
    let module_path = if context.string_text(module_path)?.is_some() {
        module_path
    } else if is_buffer(context)? {
        let bytes = context
            .view_bytes_rooted(module_path)
            .ok_or_else(|| RootedError::host("fork Buffer has no backing bytes"))?;
        context.string_rooted(&String::from_utf8_lossy(&bytes))
    } else if context.is_object_rooted(module_path)?
        && super::url_shared_vm::url_argument_text(context, module_path)?.is_some()
    {
        let undefined = context.undefined();
        super::url_shared_vm::file_url_to_path(context, undefined, &[module_path])?
    } else {
        return Err(invalid(
            context,
            module_path,
            "modulePath",
            "of type string or an instance of Buffer or URL",
        )?);
    };
    null_check(context, module_path, "modulePath")?;
    Ok(module_path)
}

/// The `args` and `options` of `fork(modulePath, args, options)`, validated. An object in the
/// `args` slot is the options.
fn fork_arguments(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(Vec<RootId>, RootId), RootedError> {
    let arguments = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let mut options = args
        .get(FORK_OPTIONS_ARG)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let arguments = if is_nullish(context, arguments) {
        Vec::new()
    } else if context.is_object_rooted(arguments)? && !context.is_array_rooted(arguments)? {
        options = arguments;
        Vec::new()
    } else {
        array(context, arguments, "args")?
    };
    if !is_nullish(context, options)
        && (!context.is_object_rooted(options)?
            || context.is_array_rooted(options)?
            || context.is_callable_rooted(options)?)
    {
        return Err(invalid(context, options, "options", "of type object")?);
    }
    Ok((arguments, options))
}

/// A null-prototype copy of the caller's options, with `shell` false.
fn fork_options(context: &mut NativeContext<'_>, options: RootId) -> Result<RootId, RootedError> {
    let copied = context.object_rooted()?;
    let null = context.null();
    context.set_prototype_rooted(copied, null)?;
    if !is_nullish(context, options) {
        for key in context.enumerable_own_keys_rooted(options, true, true)? {
            let value = context.get_property_rooted(options, key)?;
            install_members(
                context,
                copied,
                &[
                    Member::Data(Key::Rooted(key), DataValue::Capture(0)),
                ],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
    }
    let shell = context.boolean(false);
    install_members(
        context,
        copied,
        &[
            Member::Data(Key::Name("shell"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[shell],
    )?;
    Ok(copied)
}

fn fork_process(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("fork has no process"))?;
    Ok(process)
}

/// The program a fork runs: `options.execPath`, or the parent's when unset, which the options
/// then record.
fn fork_exec_path(
    context: &mut NativeContext<'_>,
    options: RootId,
    process: RootId,
) -> Result<RootId, RootedError> {
    let mut file = get(context, options, "execPath")?;
    if !context.truthy_rooted(file)? {
        file = get(context, process, "execPath")?;
        install_members(
            context,
            options,
            &[
                Member::Data(Key::Name("execPath"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[file],
        )?;
    }
    null_check(context, file, "options.execPath")?;
    Ok(file)
}

/// The Node flags a fork's child starts with: `options.execArgv`, or the parent's when unset.
fn fork_exec_argv(
    context: &mut NativeContext<'_>,
    options: RootId,
    process: RootId,
) -> Result<Vec<RootId>, RootedError> {
    let process_exec_argv = get(context, process, "execArgv")?;
    let mut exec_argv = get(context, options, "execArgv")?;
    if !context.truthy_rooted(exec_argv)? {
        exec_argv = process_exec_argv;
    }
    let mut invocation = array(context, exec_argv, "options.execArgv")?;
    for (index, value) in invocation.iter().copied().enumerate() {
        null_check(context, value, &format!("options.execArgv[{index}]"))?;
    }
    if context.strict_equal_rooted(exec_argv, process_exec_argv)? {
        drop_eval_source(context, process, &mut invocation)?;
    }
    Ok(invocation)
}

/// Removes the `-e` source the parent's `_eval` contributed to its exec arguments, when present.
fn drop_eval_source(
    context: &mut NativeContext<'_>,
    process: RootId,
    invocation: &mut Vec<RootId>,
) -> Result<(), RootedError> {
    let eval = get(context, process, "_eval")?;
    if is_nullish(context, eval) {
        return Ok(());
    }
    let mut matching = None;
    for (index, value) in invocation.iter().copied().enumerate() {
        if context.strict_equal_rooted(value, eval)? {
            matching = Some(index);
        }
    }
    if let Some(index) = matching.filter(|index| *index > 0) {
        invocation.drain(index - 1..=index);
    }
    Ok(())
}

/// `options.stdio` as the child's stdio list: a mode name, the `silent` choice, or an array
/// that must name `ipc`.
fn fork_stdio_option(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let stdio = get(context, options, "stdio")?;
    if let Some(value) = context.string_text(stdio)? {
        let mode = stdio_mode(context, value)?;
        fork_stdio(context, &mode)
    } else if !context.is_array_rooted(stdio)? {
        let silent = get(context, options, "silent")?;
        let mode = if context.truthy_rooted(silent)? {
            "pipe"
        } else {
            "inherit"
        };
        fork_stdio(context, mode)
    } else {
        require_ipc(context, stdio)?;
        Ok(stdio)
    }
}

/// A named stdio mode, which must be one Node accepts.
fn stdio_mode(context: &mut NativeContext<'_>, value: String) -> Result<String, RootedError> {
    match value.as_str() {
        "pipe" | "overlapped" | "inherit" | "ignore" => Ok(value),
        _ => Err(throw_plain_coded(
            context,
            Plain::TypeError,
            crate::modules::codes::INVALID_ARG_VALUE,
            &format!("The argument 'stdio' is invalid. Received '{value}'"),
        )),
    }
}

/// A forked child's stdio array must name `ipc`.
fn require_ipc(context: &mut NativeContext<'_>, stdio: RootId) -> Result<(), RootedError> {
    let has_ipc = array(context, stdio, "options.stdio")?
        .iter()
        .any(|value| context.string_text(*value).ok().flatten().as_deref() == Some("ipc"));
    if has_ipc {
        Ok(())
    } else {
        Err(throw_plain_coded(
            context,
            Plain::Error,
            crate::modules::codes::CHILD_PROCESS_IPC_REQUIRED,
            "Forked processes must have an IPC channel, missing value 'ipc' in options.stdio",
        ))
    }
}

fn fork_stdio(context: &mut NativeContext<'_>, mode: &str) -> Result<RootId, RootedError> {
    let mode = context.string_rooted(mode);
    let ipc = context.string_rooted("ipc");
    context.array_rooted(&[mode, mode, mode, ipc])
}
