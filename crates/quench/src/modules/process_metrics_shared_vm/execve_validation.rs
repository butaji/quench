//! `process.execve(execPath[, args[, env]])`: Node's argument checks, then the native `execve`
//! that replaces the process image.
use super::*;
use crate::modules::js::node_state;
use crate::modules::{
    node_errors_shared_vm, process_execve_shared_vm, process_warning_shared_vm,
    util_shared_vm,
};

/// The argument position of `process.execve`'s environment.
const ENVIRONMENT_ARGUMENT: usize = 2;

/// `process.execve(execPath[, args[, env]])`: validates, then replaces the process image.
pub(crate) fn public_execve(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    process_warning_shared_vm::emit_experimental(c, "process.execve")?;
    ensure_not_worker(c)?;
    let undefined = c.undefined();
    let path = args.first().copied().unwrap_or(undefined);
    if c.string_text(path)?.is_none() {
        return Err(util_shared_vm::argument_type_error(
            c, path, "execPath", "string",
        )?);
    }
    let arguments = execve_arguments(c, args.get(1).copied())?;
    validate_argument_strings(c, arguments)?;
    let environment = args.get(ENVIRONMENT_ARGUMENT).copied().unwrap_or(undefined);
    let pairs = environment_pairs(c, environment)?;
    let pairs = c.array_rooted(&pairs)?;
    process_execve_shared_vm::execve(c, undefined, &[path, arguments, pairs])
}

/// A worker cannot replace the process image.
fn ensure_not_worker(c: &mut Context<'_>) -> Result<(), RootedError> {
    if !node_state(c).borrow().modules.messaging.is_worker() {
        return Ok(());
    }
    let error = c.type_error_rooted("Calling process.execve is not supported in a worker")?;
    node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::WORKER_UNSUPPORTED_OPERATION,
    )?;
    Err(c.throw(error))
}

/// The argument array: an empty one when `given` is absent or undefined.
fn execve_arguments(c: &mut Context<'_>, given: Option<RootId>) -> Result<RootId, RootedError> {
    let arguments = match given.filter(|value| {
        !c.rooted_value(*value)
            .is_some_and(|value| value.is_undefined())
    }) {
        Some(arguments) => arguments,
        None => c.array_rooted(&[])?,
    };
    if !c.is_array_rooted(arguments)? {
        return Err(util_shared_vm::argument_type_error(
            c, arguments, "args", "Array",
        )?);
    }
    Ok(arguments)
}

/// Each argument is a string without null bytes.
fn validate_argument_strings(c: &mut Context<'_>, arguments: RootId) -> Result<(), RootedError> {
    for (index, argument) in c
        .array_like_values_rooted(arguments)?
        .into_iter()
        .enumerate()
    {
        if c.string_text(argument)?
            .is_none_or(|text| text.contains('\0'))
        {
            return Err(util_shared_vm::argument_value_error(
                c,
                argument,
                &format!("args[{index}]"),
                "must be a string without null bytes",
            )?);
        }
    }
    Ok(())
}

/// The `key=value` strings of the environment object, none when it is undefined.
fn environment_pairs(c: &mut Context<'_>, environment: RootId) -> Result<Vec<RootId>, RootedError> {
    if c.rooted_value(environment)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(Vec::new());
    }
    crate::modules::util_shared_vm::validate_object(c, environment, "env")?;
    let mut pairs = Vec::new();
    for key in c.enumerable_own_keys_rooted(environment, false, true)? {
        let value = c.get_property_rooted(environment, key)?;
        let pair = environment_pair(c, environment, key, value)?;
        pairs.push(c.string_rooted(&pair));
    }
    Ok(pairs)
}

/// One environment entry as `key=value`, whose key and value are strings without null bytes.
fn environment_pair(
    c: &mut Context<'_>,
    environment: RootId,
    key: RootId,
    value: RootId,
) -> Result<String, RootedError> {
    match (c.string_text(key)?, c.string_text(value)?) {
        (Some(key), Some(value)) if !key.contains('\0') && !value.contains('\0') => {
            Ok(format!("{key}={value}"))
        }
        _ => Err(util_shared_vm::argument_value_error(
            c,
            environment,
            "env",
            "must be an object with string keys and values without null bytes",
        )?),
    }
}
