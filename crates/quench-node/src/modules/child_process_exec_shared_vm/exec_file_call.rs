//! `execFile`: operand normalization, the spawn, and the output and completion wiring.
use super::*;
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::ensure_built;

pub(crate) fn exec_file(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let file = args.first().copied().unwrap_or(undefined);
    let (arguments, source_options, callback) = exec_file_operands(context, args)?;
    let arguments = argument_array(context, arguments)?;
    let options = exec_file_options(context, source_options)?;
    let (timeout, max_buffer, kill_signal) = exec_file_limits(context, options)?;
    let (child, buffer) = spawn_exec_file(context, file, arguments, options)?;
    let mut encoding = get(context, options, "encoding")?;
    let is_encoding = call_method(context, buffer, "isEncoding", &[encoding])?;
    if !context.truthy_rooted(is_encoding)? {
        encoding = context.null();
    }
    let stdout = context.array_rooted(&[])?;
    let stderr = context.array_rooted(&[])?;
    let state = new_exec_state(
        context,
        &[
            ("callback", callback),
            ("Buffer", buffer),
            ("encoding", encoding),
            ("stdout", stdout),
            ("stderr", stderr),
            ("file", file),
            ("arguments", arguments),
            ("child", child),
            ("maxBuffer", max_buffer),
            ("killSignal", kill_signal),
        ],
    )?;
    attach_child_listeners(context, state, child, encoding)?;
    arm_timeout(context, state, timeout)?;
    Ok(child)
}

/// The timeout and maxBuffer limits, validated, and the kill signal.
fn exec_file_limits(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let timeout = get(context, options, "timeout")?;
    let max_buffer = get(context, options, "maxBuffer")?;
    validate_limit(context, timeout, "timeout", true)?;
    validate_limit(context, max_buffer, "options.maxBuffer", false)?;
    let kill_signal = get(context, options, "killSignal")?;
    Ok((timeout, max_buffer, kill_signal))
}

/// Spawns the file without its timeout, returning the child and the Buffer constructor's module.
fn spawn_exec_file(
    context: &mut NativeContext<'_>,
    file: RootId,
    arguments: RootId,
    options: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let undefined = context.undefined();
    // execFile owns the timeout transition; the underlying spawn has none.
    let zero = context.number(0.0);
    set(context, options, "timeout", zero)?;
    let data = context.host_function_data()?;
    let spawn = get(context, data, "0")?;
    let buffer = get(context, data, "1")?;
    let signal = get(context, options, "signal")?;
    super::super::util_shared_vm::validate_abort_signal(context, signal, "options.signal")?;
    let child = context.call_rooted(spawn, undefined, &[file, arguments, options])?;
    Ok((child, buffer))
}

/// The `(arguments, options, callback)` operands of `execFile`, after its optional
/// arguments are shifted into place and checked.
/// The argument position of `execFile`'s options operand.
const OPTIONS_OPERAND: usize = 2;
/// The argument position of `execFile`'s callback operand.
const CALLBACK_OPERAND: usize = 3;

fn exec_file_operands(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId, RootId), RootedError> {
    let undefined = context.undefined();
    let mut arguments = args.get(1).copied().unwrap_or(undefined);
    let mut options = args.get(OPTIONS_OPERAND).copied().unwrap_or(undefined);
    let mut callback = args.get(CALLBACK_OPERAND).copied().unwrap_or(undefined);
    shift_optional_operands(context, &mut arguments, &mut options, &mut callback)?;
    check_operands(context, options, callback)?;
    Ok((arguments, options, callback))
}

/// Moves a callback or an options object into its slot when `execFile` was called
/// with the optional arguments omitted.
fn shift_optional_operands(
    context: &mut NativeContext<'_>,
    arguments: &mut RootId,
    options: &mut RootId,
    callback: &mut RootId,
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    let (arguments_value, options_value) = (*arguments, *options);
    if context.is_callable_rooted(arguments_value)? {
        *callback = arguments_value;
        *arguments = undefined;
        *options = undefined;
    } else if !is_nullish(context, arguments_value)
        && context.is_object_rooted(arguments_value)?
        && !context.is_array_rooted(arguments_value)?
    {
        *callback = options_value;
        *options = arguments_value;
        *arguments = undefined;
    }
    if context.is_callable_rooted(*options)? {
        *callback = *options;
        *options = undefined;
    }
    Ok(())
}

fn check_operands(
    context: &mut NativeContext<'_>,
    options: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if !is_nullish(context, options)
        && (!context.is_object_rooted(options)? || context.is_array_rooted(options)?)
    {
        return Err(super::super::util_shared_vm::argument_type_error(
            context, options, "options", "object",
        )?);
    }
    ensure_built(
        !(!is_nullish(context, callback) && !context.is_callable_rooted(callback)?),
        || {
            super::super::util_shared_vm::argument_type_error(
                context, callback, "callback", "function",
            )
        },
    )?;
    Ok(())
}

/// The argument list as an array: a missing list is empty, an array-like is copied.
fn argument_array(
    context: &mut NativeContext<'_>,
    arguments: RootId,
) -> Result<RootId, RootedError> {
    if is_nullish(context, arguments) {
        return context.array_rooted(&[]);
    }
    if !context.is_array_rooted(arguments)? {
        return Ok(arguments);
    }
    let length = get(context, arguments, "length")?;
    let length = number_option(context, length).unwrap_or(0.0) as usize;
    let values = (0..length)
        .map(|index| get(context, arguments, &index.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    context.array_rooted(&values)
}

/// A fresh options object: execFile's defaults, then the caller's own enumerable options.
fn exec_file_options(
    context: &mut NativeContext<'_>,
    source_options: RootId,
) -> Result<RootId, RootedError> {
    let options = context.null_object_rooted()?;
    let utf8 = context.string_rooted("utf8");
    let zero = context.number(0.0);
    let max = context.number(DEFAULT_MAX_BUFFER);
    let sigterm = context.string_rooted("SIGTERM");
    for (name, value) in [
        ("encoding", utf8),
        ("timeout", zero),
        ("maxBuffer", max),
        ("killSignal", sigterm),
    ] {
        set(context, options, name, value)?;
    }
    if !is_nullish(context, source_options) {
        for key in context.enumerable_own_keys_rooted(source_options, true, true)? {
            let value = context.get_property_rooted(source_options, key)?;
            context.set_property_rooted(options, key, value, options)?;
        }
    }
    Ok(options)
}

fn new_exec_state(
    context: &mut NativeContext<'_>,
    fields: &[(&str, RootId)],
) -> Result<RootId, RootedError> {
    let state = context.null_object_rooted()?;
    for &(name, value) in fields {
        set(context, state, name, value)?;
    }
    Ok(state)
}

/// Routes the child's stdout, stderr, error and close events to the shared state.
fn attach_child_listeners(
    context: &mut NativeContext<'_>,
    state: RootId,
    child: RootId,
    encoding: RootId,
) -> Result<(), RootedError> {
    for event in ["stdout", "stderr", "error", "close"] {
        let kind = context.string_rooted(event);
        let data = context.array_rooted(&[state, kind])?;
        let handler = context.host_function_with_data(operation!("execFileEvent"), data)?;
        let (emitter, name) = if matches!(event, "stdout" | "stderr") {
            (get(context, child, event)?, "data")
        } else {
            (child, event)
        };
        if !is_nullish(context, emitter) {
            if matches!(event, "stdout" | "stderr") && !is_nullish(context, encoding) {
                call_method(context, emitter, "setEncoding", &[encoding])?;
            }
            let name = context.string_rooted(name);
            call_method(context, emitter, "on", &[name, handler])?;
        }
    }
    Ok(())
}

fn arm_timeout(
    context: &mut NativeContext<'_>,
    state: RootId,
    timeout: RootId,
) -> Result<(), RootedError> {
    if number_option(context, timeout).is_some_and(|timeout| timeout > 0.0) {
        let kind = context.string_rooted("timeout");
        let data = context.array_rooted(&[state, kind])?;
        let handler = context.host_function_with_data(operation!("execFileEvent"), data)?;
        let global = context.global_root()?;
        let timer = call_method(context, global, "setTimeout", &[handler, timeout])?;
        set(context, state, "timer", timer)?;
    }
    Ok(())
}
