//! `process.env.loadEnvFile`: reading a dotenv file under the permission model into `process.env`.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{plain_coded, plain_text_coded, ErrorClass};

pub(crate) fn load_env_file(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path_text = dotenv_path_argument(context, args)?;
    let path = dotenv_file_path(context, &path_text);
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process.loadEnvFile called without process root"))?;
    check_dotenv_read_permission(context, process, &path_text)?;
    let contents = std::fs::read_to_string(&path)
        .map_err(|error| dotenv_file_error(context, &path_text, error))?;
    let env_key = context.string_rooted("env");
    let env = context.get_property_rooted(process, env_key)?;
    import_dotenv_entries(context, env, &contents)?;
    Ok(context.undefined())
}

/// The path `loadEnvFile` names: `.env` when none is given, else a string.
fn dotenv_path_argument(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<String, RootedError> {
    match args.first().copied() {
        None => Ok(".env".to_owned()),
        Some(path) => match context.string_text(path)? {
            Some(path) => Ok(path),
            None => Err(throw_process_error(
                context,
                "The \"path\" argument must be of type string",
                crate::modules::codes::INVALID_ARG_TYPE,
                true,
            )?),
        },
    }
}

/// The file a dotenv path names: as given when absolute, else relative to the working directory.
fn dotenv_file_path(context: &mut NativeContext<'_>, path_text: &str) -> std::path::PathBuf {
    let cwd = node_state(context).borrow().cwd.path();
    let requested = std::path::Path::new(path_text);
    if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        cwd.join(requested)
    }
}

/// Refuses the read unless the permission model allows `fs.read` of the file, or its audit
/// flag is set.
fn check_dotenv_read_permission(
    context: &mut NativeContext<'_>,
    process: RootId,
    path_text: &str,
) -> Result<(), RootedError> {
    let permission_key = context.string_rooted("permission");
    let permission = context.get_property_rooted(process, permission_key)?;
    if context.is_object_rooted(permission)? {
        let has_key = context.string_rooted("has");
        let has = context.get_property_rooted(permission, has_key)?;
        if context.is_callable_rooted(has)? {
            let scope = context.string_rooted("fs.read");
            let reference = context.string_rooted(path_text);
            let allowed = context.call_rooted(has, permission, &[scope, reference])?;
            let allowed = context.truthy_rooted(allowed)?;
            let audit = node_state(context)
                .borrow()
                .config
                .cli
                .enabled("--permission-audit");
            ensure(!(!allowed && !audit), || {
                dotenv_permission_error(context, path_text)
            })?;
        }
    }
    Ok(())
}

/// Installs each `.env` entry that `process.env` does not already hold, in the process
/// environment too.
fn import_dotenv_entries(
    context: &mut NativeContext<'_>,
    env: RootId,
    contents: &str,
) -> Result<(), RootedError> {
    for (key_text, value_text) in crate::modules::util_env::parse_env_file(contents) {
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
        ensure(context.set_property_rooted(env, key, value, env)?, || {
            RootedError::host("cannot set process.env variable")
        })?;
        // SAFETY: this synchronous Node API mirrors Node's process.env update;
        // the environment is observed only at host process boundaries.
        unsafe { std::env::set_var(&key_text, &value_text) };
        crate::modules::util_env::env_changed(&key_text);
    }
    Ok(())
}

fn dotenv_permission_error(context: &mut NativeContext<'_>, path: &str) -> RootedError {
    let message =
        "Access to this API has been restricted. Use --allow-fs-read to manage permissions.";
    let error = match plain_coded(
        context,
        ErrorClass::Error,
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
        let escaped = single_quote_escaped(path);
        if let Err(error) = set_text(
            context,
            error,
            "stack",
            &format!(
                "{stack}\n    code: '{code}',\n    permission: 'FileSystemRead',\n    resource: '{escaped}'",
                code = crate::modules::codes::ACCESS_DENIED.as_str()
            ),
        ) {
            return error;
        }
    }
    context.throw(error)
}

/// `path` escaped for a single-quoted entry of an error's stack.
fn single_quote_escaped(path: &str) -> String {
    path.replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn dotenv_file_error(
    context: &mut NativeContext<'_>,
    path: &str,
    error: std::io::Error,
) -> RootedError {
    let details = crate::modules::fs_error_details::error_details("open", Some(path), &error);
    let error_root =
        match plain_text_coded(context, ErrorClass::Error, details.code, &details.message) {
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
