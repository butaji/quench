//! `process.env`: the environment object, its property traps and `process.loadEnvFile`.

use super::*;
use crate::modules::js::node_state;
use crate::modules::node_errors_shared_vm::{Plain, plain_coded, throw_with_code};

pub(crate) fn set_env(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(key_root) = args.first().copied() else {
        return Err(RootedError::host("process.env setter is missing a key"));
    };
    let Some(value_root) = args.get(1).copied() else {
        return Err(RootedError::host("process.env setter is missing a value"));
    };
    let key = context.string_text(key_root)?.unwrap_or_default();
    let value = context.string_text(value_root)?.unwrap_or_default();
    if key.contains('=') || key.contains('\0') || value.contains('\0') {
        let error = context.type_error_rooted("Invalid process.env key or value")?;
        return Err(context.throw(error));
    }
    // SAFETY: the shared VM serializes host environment reads and writes for
    // this process, matching Node's process.env behavior.
    unsafe { std::env::set_var(&key, &value) };
    crate::modules::util_env::env_changed(&key);
    Ok(context.undefined())
}

pub(crate) fn delete_env(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(key_root) = args.first().copied() else {
        return Err(RootedError::host("process.env deleter is missing a key"));
    };
    let key = context.string_text(key_root)?.unwrap_or_default();
    if key.contains('=') || key.contains('\0') {
        let error = context.type_error_rooted("Invalid process.env key")?;
        return Err(context.throw(error));
    }
    // SAFETY: see `set_env`; this is the matching process.env deletion path.
    unsafe { std::env::remove_var(&key) };
    crate::modules::util_env::env_changed(&key);
    Ok(context.undefined())
}

pub(crate) fn load_env_file(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path_text = match args.first().copied() {
        None => ".env".to_owned(),
        Some(path) => match context.string_text(path)? {
            Some(path) => path,
            None => {
                return Err(throw_process_error(
                    context,
                    "The \"path\" argument must be of type string",
                    crate::modules::codes::INVALID_ARG_TYPE,
                    true,
                )?);
            }
        },
    };
    let cwd = node_state(context).borrow().cwd.path();
    let requested = std::path::Path::new(&path_text);
    let path = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        cwd.join(requested)
    };
    let process = node_state(context)
        .borrow()
        .process_module
        .ok_or_else(|| RootedError::host("process.loadEnvFile called without process root"))?;
    let permission_key = context.string_rooted("permission");
    let permission = context.get_property_rooted(process, permission_key)?;
    if context.is_object_rooted(permission)? {
        let has_key = context.string_rooted("has");
        let has = context.get_property_rooted(permission, has_key)?;
        if context.is_callable_rooted(has)? {
            let scope = context.string_rooted("fs.read");
            let reference = context.string_rooted(&path_text);
            let allowed = context.call_rooted(has, permission, &[scope, reference])?;
            let allowed = context.truthy_rooted(allowed)?;
            let audit = node_state(context)
                .borrow()
                .cli_options
                .enabled("--permission-audit");
            if !allowed && !audit {
                return Err(dotenv_permission_error(context, &path_text));
            }
        }
    }
    let contents = std::fs::read_to_string(&path)
        .map_err(|error| dotenv_file_error(context, &path_text, error))?;
    let env_key = context.string_rooted("env");
    let env = context.get_property_rooted(process, env_key)?;
    for (key_text, value_text) in crate::modules::util_env::parse_env_file(&contents) {
        if std::env::var_os(&key_text).is_some() {
            continue;
        }
        let key = context.string_rooted(&key_text);
        let existing = context.get_property_rooted(env, key)?;
        if !context
            .rooted_value(existing)
            .is_some_and(Value::is_undefined)
        {
            continue;
        }
        let value = context.string_rooted(&value_text);
        if !context.set_property_rooted(env, key, value, env)? {
            return Err(RootedError::host("cannot set process.env variable"));
        }
        // SAFETY: this synchronous Node API mirrors Node's process.env update;
        // the environment is observed only at host process boundaries.
        unsafe { std::env::set_var(&key_text, &value_text) };
        crate::modules::util_env::env_changed(&key_text);
    }
    Ok(context.undefined())
}

fn dotenv_permission_error(context: &mut NativeContext<'_>, path: &str) -> RootedError {
    let message =
        "Access to this API has been restricted. Use --allow-fs-read to manage permissions.";
    let error = match plain_coded(
        context,
        Plain::Error,
        crate::modules::codes::ACCESS_DENIED,
        message,
    ) {
        Ok(error) => error,
        Err(error) => return error,
    };
    for (name, value) in [("permission", "FileSystemRead"), ("resource", path)] {
        if let Err(error) = set_text(context, error, name, value) {
            return error;
        }
    }
    let stack_key = context.string_rooted("stack");
    let stack = match context.get_property_rooted(error, stack_key) {
        Ok(stack) => stack,
        Err(error) => return error,
    };
    if let Some(stack) = context.string_text(stack).ok().flatten() {
        let escaped = path
            .replace('\\', "\\\\")
            .replace('\'', "\\'")
            .replace('\r', "\\r")
            .replace('\n', "\\n");
        if let Err(error) = set_text(
            context,
            error,
            "stack",
            &format!(
                "{stack}\n    code: '{code}',\n    permission: 'FileSystemRead',\n    resource: '{escaped}'",
                code = crate::modules::codes::ACCESS_DENIED
            ),
        ) {
            return error;
        }
    }
    context.throw(error)
}

fn dotenv_file_error(
    context: &mut NativeContext<'_>,
    path: &str,
    error: std::io::Error,
) -> RootedError {
    let details = crate::modules::fs_error_details::error_details("open", Some(path), &error);
    let error_root = match plain_coded(context, Plain::Error, details.code, &details.message) {
        Ok(error) => error,
        Err(error) => return error,
    };
    if let Err(error) = set_text(context, error_root, "syscall", &details.syscall) {
        return error;
    }
    if let Some(path) = details.path.as_deref() {
        if let Err(error) = set_text(context, error_root, "path", path) {
            return error;
        }
    }
    let errno = context.number(details.errno as f64);
    let errno_key = context.string_rooted("errno");
    if !matches!(
        context.set_property_rooted(error_root, errno_key, errno, error_root),
        Ok(true)
    ) {
        return RootedError::host("cannot set process.loadEnvFile errno");
    }
    context.throw(error_root)
}

/// Whether the environment `process.env` starts from (`environment`) holds `name` with a
/// non-empty value, without copying it.
pub(crate) fn environment_names(context: &mut NativeContext<'_>, name: &str) -> bool {
    environment_is(context, name, |value| !value.is_empty())
}

/// The environment `process.env` starts from: a worker's own, else the OS environment.
pub(crate) fn environment(context: &mut NativeContext<'_>) -> Vec<(String, String)> {
    let worker_env = node_state(context)
        .borrow()
        .messaging
        .context
        .as_ref()
        .map(|worker| worker.env.clone());
    worker_env.unwrap_or_else(|| std::env::vars().collect())
}

/// Whether the environment `environment` reads sets `name` to `value`: one lookup, where
/// `environment` copies every variable.
pub(crate) fn environment_is(
    context: &mut NativeContext<'_>,
    name: &str,
    value: impl Fn(&str) -> bool,
) -> bool {
    let shared = node_state(context);
    let state = shared.borrow();
    match state.messaging.context.as_ref() {
        Some(worker) => worker
            .env
            .iter()
            .any(|(each, set)| each == name && value(set)),
        None => std::env::var_os(name).is_some_and(|set| value(&set.to_string_lossy())),
    }
}

/// `process.env`: the environment as Node's bootstrap reads it, less an IPC channel's own
/// variables.
pub(crate) fn initialize_env(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::startup_snapshot::refuse_process_state(context, "process.env")?;
    let process = node_state(context)
        .borrow()
        .process_module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let env = context.object_rooted()?;
    for (name, value) in environment(context) {
        // The parallel harness's private result channel is no variable of the guest's.
        if name == CASE_RESULT_ENV {
            continue;
        }
        if node_state(context).borrow().process_ipc.channel.is_some()
            && matches!(
                name.as_str(),
                "NODE_CHANNEL_FD" | "NODE_CHANNEL_SERIALIZATION_MODE"
            )
        {
            continue;
        }
        // One entry's handles at a time, however large the environment.
        context.scoped(|context| {
            let key = context.string_rooted(&name);
            let value = context.string_rooted(&value);
            if !context.set_property_rooted(env, key, value, env)? {
                return Err(RootedError::host("cannot install process.env entry"));
            }
            Ok(())
        })?;
    }
    // `process.env` is a Proxy whose traps keep its target and the process environment
    // in step, with Node's string conversion and descriptor rules.
    let handler = context.null_object_rooted()?;
    for (trap, operation) in [
        (
            "set",
            crate::host::shared_vm::marked_operation!("processEnvSet"),
        ),
        (
            "defineProperty",
            crate::host::shared_vm::marked_operation!("processEnvDefineProperty"),
        ),
        (
            "deleteProperty",
            crate::host::shared_vm::marked_operation!("processEnvDeleteProperty"),
        ),
    ] {
        let function = context.host_function_named(operation.id(), trap)?;
        context.assign_named_property_rooted(handler, trap, function)?;
    }
    let global = context.global_root()?;
    let proxy_key = context.string_rooted("Proxy");
    let proxy = context.get_property_rooted(global, proxy_key)?;
    let env = context.construct_rooted(proxy, proxy, &[env, handler])?;
    let key = context.string_rooted("env");
    context.define_data_property_rooted(process, key, env, true, true, true)?;
    Ok(context.undefined())
}

fn env_argument(context: &mut NativeContext<'_>, args: &[RootId], index: usize) -> RootId {
    match args.get(index) {
        Some(value) => *value,
        None => context.undefined(),
    }
}

/// The `TypeError` converting a Symbol to a string throws.
fn symbol_conversion_error(context: &mut NativeContext<'_>) -> Result<RootedError, RootedError> {
    let error = context.type_error_rooted("Cannot convert a Symbol value to a string")?;
    Ok(context.throw(error))
}

/// Stores `text` under `key` on the env target as Node's environment stores every key (a
/// data property, so no inherited setter such as `__proto__`'s runs), and in the process
/// environment.
fn env_store(
    context: &mut NativeContext<'_>,
    target: RootId,
    key: RootId,
    text: &str,
) -> Result<RootId, RootedError> {
    let value = context.string_rooted(text);
    let stored = context.define_data_property_rooted(target, key, value, true, true, true)?;
    if stored {
        let missing = context.undefined();
        let name = context.to_string(key)?;
        let name = context.string_rooted(&name);
        set_env(context, missing, &[name, value])?;
    }
    Ok(context.boolean(stored))
}

/// `process.env`'s `set` trap.
pub(crate) fn env_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (target, key, value) = (
        env_argument(context, args, 0),
        env_argument(context, args, 1),
        env_argument(context, args, 2),
    );
    if context.is_symbol_rooted(key)? || context.is_symbol_rooted(value)? {
        return Err(symbol_conversion_error(context)?);
    }
    if context.string_text(key)?.is_some_and(|key| key.is_empty()) {
        return Ok(context.boolean(true));
    }
    let primitive = context.string_text(value)?.is_some()
        || context
            .rooted_value(value)
            .is_some_and(|value| value.as_number().is_some() || value.as_bool().is_some());
    let pending = node_state(context)
        .borrow()
        .exec_argv
        .iter()
        .any(|flag| flag == "--pending-deprecation");
    if !primitive && pending {
        let process = node_state(context)
            .borrow()
            .process_module
            .ok_or_else(|| RootedError::host("process is not initialized"))?;
        let emit_key = context.string_rooted("emitWarning");
        let emit = context.get_property_rooted(process, emit_key)?;
        let message = context.string_rooted("Assigning any value other than a string, number, or boolean to a process.env property is deprecated. Please make sure to convert the value to a string before setting process.env with it.");
        let options = context.object_rooted()?;
        let kind = context.string_rooted("DeprecationWarning");
        context.assign_named_property_rooted(options, "type", kind)?;
        let code = context.string_rooted("DEP0104");
        context.assign_named_property_rooted(options, "code", code)?;
        context.call_rooted(emit, process, &[message, options])?;
    }
    let text = context.to_string(value)?;
    env_store(context, target, key, &text)
}

fn invalid_env_descriptor(
    context: &mut NativeContext<'_>,
    message: &str,
) -> Result<RootedError, RootedError> {
    let error = context.type_error_rooted(message)?;
    Ok(throw_with_code(
        context,
        error,
        crate::modules::codes::INVALID_OBJECT_DEFINE_PROPERTY,
    ))
}

/// `process.env`'s `defineProperty` trap: only configurable, writable, enumerable data
/// descriptors, stored as strings.
pub(crate) fn env_define_property(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (target, key, descriptor) = (
        env_argument(context, args, 0),
        env_argument(context, args, 1),
        env_argument(context, args, 2),
    );
    if context.is_symbol_rooted(key)? {
        return Err(invalid_env_descriptor(
            context,
            "'process.env' does not accept symbol properties",
        )?);
    }
    if context.string_text(key)?.is_some_and(|key| key.is_empty()) {
        return Ok(context.boolean(true));
    }
    let get_key = context.string_rooted("get");
    let set_key = context.string_rooted("set");
    if context.has_property_rooted(descriptor, get_key)?
        || context.has_property_rooted(descriptor, set_key)?
    {
        return Err(invalid_env_descriptor(
            context,
            "'process.env' does not accept an accessor(getter/setter) descriptor",
        )?);
    }
    let yes = context.boolean(true);
    for flag in ["configurable", "writable", "enumerable"] {
        let key = context.string_rooted(flag);
        let value = context.get_property_rooted(descriptor, key)?;
        if !context.strict_equal_rooted(value, yes)? {
            return Err(invalid_env_descriptor(
                context,
                "'process.env' only accepts a configurable, writable, and enumerable data descriptor",
            )?);
        }
    }
    let value_key = context.string_rooted("value");
    let value = context.get_property_rooted(descriptor, value_key)?;
    if context.is_symbol_rooted(value)? {
        return Err(symbol_conversion_error(context)?);
    }
    let text = context.to_string(value)?;
    env_store(context, target, key, &text)
}

/// `process.env`'s `deleteProperty` trap.
pub(crate) fn env_delete_property(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (target, key) = (
        env_argument(context, args, 0),
        env_argument(context, args, 1),
    );
    let deleted = context.delete_property_rooted(target, key)?;
    let named = !context.is_symbol_rooted(key)?
        && !context.string_text(key)?.is_some_and(|key| key.is_empty());
    if deleted && named {
        let missing = context.undefined();
        let name = context.to_string(key)?;
        let name = context.string_rooted(&name);
        delete_env(context, missing, &[name])?;
    }
    Ok(context.boolean(deleted))
}
