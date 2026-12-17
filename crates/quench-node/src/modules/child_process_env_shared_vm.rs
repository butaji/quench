//! Child environment enumeration and coercion shared by async and sync spawn.

use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};
use quench_runtime::{NativeContext, RootId, RootedError};
use std::{collections::HashSet, process::Command};

use crate::modules::js::get;

// Node intentionally includes enumerable prototype properties. A nearer own
// property shadows an inherited key even when the nearer property is hidden.
fn keys(
    context: &mut NativeContext<'_>,
    env: RootId,
) -> Result<Vec<(String, RootId)>, RootedError> {
    let mut current = env;
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    loop {
        collect_enumerable(context, current, &mut seen, &mut keys)?;
        current = context.prototype_rooted(current)?;
        if context
            .rooted_value(current)
            .is_some_and(|value| value.is_null())
        {
            break;
        }
    }
    #[cfg(windows)]
    {
        order_for_windows(&mut keys);
    }
    Ok(keys)
}

/// Appends the enumerable string keys of one object that no nearer object already named.
fn collect_enumerable(
    context: &mut NativeContext<'_>,
    current: RootId,
    seen: &mut HashSet<String>,
    keys: &mut Vec<(String, RootId)>,
) -> Result<(), RootedError> {
    for key in context.own_keys_rooted(current)? {
        let Some(name) = context.string_text(key)? else {
            continue;
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        let descriptor = context.own_property_descriptor_rooted(current, key)?;
        if context
            .rooted_value(descriptor)
            .is_some_and(|value| value.is_undefined())
        {
            continue;
        }
        let enumerable = get(context, descriptor, "enumerable")?;
        if context.truthy_rooted(enumerable)? {
            keys.push((name, key));
        }
    }
    Ok(())
}

/// Windows environment names are case-insensitive: sort them and keep the first of each.
#[cfg(windows)]
fn order_for_windows(keys: &mut Vec<(String, RootId)>) {
    keys.sort_by_key(|(name, _)| name.encode_utf16().collect::<Vec<_>>());
    let mut seen = HashSet::new();
    keys.retain(|(name, _)| seen.insert(name.to_uppercase()));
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
        let undefined = context.undefined();
        let quoted = super::util_shared_vm::inspect_quote(context, undefined, &[value])?;
        let quoted = context.to_string(quoted)?;
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_VALUE,
            &format!(
                "The property '{name}' must be a string without null bytes. Received {quoted}"
            ),
        ));
    }
    Ok(())
}

pub(crate) fn configure(
    context: &mut NativeContext<'_>,
    command: &mut Command,
    env: RootId,
) -> Result<(), RootedError> {
    let keys = keys(context, env)?;
    command.env_clear();
    for (name, key) in keys {
        let value = context.get_property_rooted(env, key)?;
        if context
            .rooted_value(value)
            .is_some_and(|value| value.is_undefined())
        {
            continue;
        }
        let argument = format!("options.env['{name}']");
        null_check(context, key, &argument)?;
        null_check(context, value, &argument)?;
        command.env(name, context.to_string(value)?);
    }
    Ok(())
}
