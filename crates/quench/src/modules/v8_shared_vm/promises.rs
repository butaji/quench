//! `node:v8` promise hooks: the per-kind hook registry and its stop functions.

use super::object_with_methods;
use crate::modules::js::{Context, arg, get, is_undefined, put};
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{RootId, RootedError};

/// The promise hook kinds, in `promiseHooks`' order: `(kind, register function, hook argument)`.
const PROMISE_HOOKS: [(&str, &str, &str); 4] = [
    ("init", "onInit", "initHook"),
    ("before", "onBefore", "beforeHook"),
    ("after", "onAfter", "afterHook"),
    ("settled", "onSettled", "settledHook"),
];

/// The registry `promise_hooks_shared_vm` emits to: each kind's hooks, and `emit`.
fn promise_hook_registry(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0builtin:v8-promise-hooks", |c| {
        let registry = c.null_object_rooted()?;
        for (kind, _, _) in PROMISE_HOOKS {
            let hooks = c.array_rooted(&[])?;
            put(c, registry, kind, hooks)?;
        }
        let emit = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("v8PromiseHooksEmit"),
            "emit",
            registry,
        )?;
        put(c, registry, "emit", emit)?;
        Ok(registry)
    })
}

fn hook_kind(c: &mut Context<'_>) -> Result<usize, RootedError> {
    let kind = c.host_function_data()?;
    let kind = c.to_number(kind)? as usize;
    Ok(kind.min(PROMISE_HOOKS.len() - 1))
}

/// `promiseHooks.onInit(hook)` and its siblings: subscribe `hook`, returning its stop.
pub(crate) fn add_promise_hook(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let kind = hook_kind(c)?;
    let (name, _, argument_name) = PROMISE_HOOKS[kind];
    let hook = arg(c, args, 0);
    validate_function(c, hook, argument_name)?;
    let registry = promise_hook_registry(c)?;
    let hooks = get(c, registry, name)?;
    let mut list = c.array_like_values_rooted(hooks)?;
    list.push(hook);
    let hooks = c.array_rooted(&list)?;
    put(c, registry, name, hooks)?;
    crate::modules::promise_hooks_shared_vm::set_registry(c, registry, &[registry])?;
    let kind = c.number(kind as f64);
    let data = c.array_rooted(&[kind, hook])?;
    c.host_function_named_with_data(
        crate::host::shared_vm::operation!("v8PromiseHookStop"),
        "stop",
        data,
    )
}

/// A hook's stop: unsubscribe it; with no hook left, promises are no longer observed.
pub(crate) fn stop_promise_hook(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let [kind, hook] = match c.array_like_values_rooted(data)?[..] {
        [kind, hook] => [kind, hook],
        _ => return Err(RootedError::host("promise hook stop data")),
    };
    let kind = (c.to_number(kind)? as usize).min(PROMISE_HOOKS.len() - 1);
    let registry = promise_hook_registry(c)?;
    let name = PROMISE_HOOKS[kind].0;
    let hooks = get(c, registry, name)?;
    let mut list = c.array_like_values_rooted(hooks)?;
    let mut position = None;
    for (index, candidate) in list.iter().enumerate() {
        if c.strict_equal_rooted(*candidate, hook)? {
            position = Some(index);
            break;
        }
    }
    if let Some(index) = position {
        list.remove(index);
    }
    let hooks = c.array_rooted(&list)?;
    put(c, registry, name, hooks)?;
    let mut any = false;
    for (kind, _, _) in PROMISE_HOOKS {
        let hooks = get(c, registry, kind)?;
        any |= !c.array_like_values_rooted(hooks)?.is_empty();
    }
    if !any {
        crate::modules::promise_hooks_shared_vm::clear_registry(c);
    }
    Ok(c.undefined())
}

/// The registry's `emit(kind, ...args)`: run that kind's hooks.
pub(crate) fn emit_promise_hooks(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let registry = c.host_function_data()?;
    let kind = arg(c, args, 0);
    let kind = c.to_string(kind)?;
    let hooks = get(c, registry, &kind)?;
    let undefined = c.undefined();
    for hook in c.array_like_values_rooted(hooks)? {
        c.call_rooted(hook, undefined, args.get(1..).unwrap_or_default())?;
    }
    Ok(undefined)
}

/// `promiseHooks.createHook({ init, before, after, settled })`: one stop for them all.
pub(crate) fn create_promise_hook(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let hooks = arg(c, args, 0);
    let hooks = if is_undefined(c, hooks) {
        c.object_rooted()?
    } else {
        hooks
    };
    let mut stops = Vec::new();
    for (kind, (name, _, _)) in PROMISE_HOOKS.iter().enumerate() {
        let hook = get(c, hooks, name)?;
        if c.truthy_rooted(hook)? {
            let kind = c.number(kind as f64);
            let add = c.host_function_named_with_data(
                crate::host::shared_vm::operation!("v8AddPromiseHook"),
                name,
                kind,
            )?;
            stops.push(c.call_rooted(add, receiver, &[hook])?);
        }
    }
    let stops = c.array_rooted(&stops)?;
    c.host_function_named_with_data(
        crate::host::shared_vm::operation!("v8PromiseHooksStopAll"),
        "",
        stops,
    )
}

pub(crate) fn stop_all_promise_hooks(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let stops = c.host_function_data()?;
    let undefined = c.undefined();
    for stop in c.array_like_values_rooted(stops)? {
        c.call_rooted(stop, undefined, &[])?;
    }
    Ok(undefined)
}

pub(super) fn promise_hooks(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let object = object_with_methods(
        c,
        &[(
            "createHook",
            crate::host::shared_vm::marked_operation!("v8CreatePromiseHook"),
        )],
    )?;
    for (kind, (_, name, _)) in PROMISE_HOOKS.iter().enumerate() {
        let kind = c.number(kind as f64);
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("v8AddPromiseHook"),
            name,
            kind,
        )?;
        put(c, object, name, function)?;
    }
    Ok(object)
}
