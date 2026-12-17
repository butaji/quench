//! Validation and installation of the hook callbacks a `setHooks` call supplies.

use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

pub(crate) fn initialize_hook(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let hook = args.first().copied().unwrap_or(undefined);
    let api = context.host_function_data()?;
    check_hook_callbacks(context, args)?;
    let track = args
        .get(HookKind::ALL.len() + 1)
        .copied()
        .unwrap_or(undefined);
    check_track_promises(context, track)?;
    let no_promise = context
        .rooted_value(track)
        .is_some_and(|v| v.as_bool() == Some(false));
    let promise = args.get(HookKind::ALL.len()).copied().unwrap_or(undefined);
    for (index, kind) in HookKind::ALL.iter().enumerate() {
        let value = args.get(index + 1).copied().unwrap_or(undefined);
        let key = key(context, api, *kind)?;
        context.assign_property_rooted(hook, key, value)?;
    }
    check_no_promise_resolve(context, no_promise, promise)?;
    let key = get(context, api, "noPromiseKey")?;
    let value = context.boolean(no_promise);
    context.assign_property_rooted(hook, key, value)?;
    Ok(undefined)
}

/// Rejects a hook callback slot that is neither undefined nor callable.
fn check_hook_callbacks(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    for (index, kind) in HookKind::ALL.iter().enumerate() {
        let value = args.get(index + 1).copied().unwrap_or(undefined);
        if !context
            .rooted_value(value)
            .is_some_and(|v| v.is_undefined())
            && !context.is_callable_rooted(value)?
        {
            return Err(throw_plain_coded(
                context,
                ErrorClass::TypeError,
                crate::modules::codes::ASYNC_CALLBACK,
                &format!("hook.{} must be a function", kind.name()),
            ));
        }
    }
    Ok(())
}

/// Rejects a `trackPromises` option that is neither undefined nor a boolean.
fn check_track_promises(context: &mut NativeContext<'_>, track: RootId) -> Result<(), RootedError> {
    if context
        .rooted_value(track)
        .is_some_and(|v| v.is_undefined() || v.as_bool().is_some())
    {
        return Ok(());
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        context,
        track,
        "trackPromises",
        "boolean",
    )?)
}

/// `trackPromises: false` cannot be combined with a callable `promiseResolve` hook.
fn check_no_promise_resolve(
    context: &mut NativeContext<'_>,
    no_promise: bool,
    promise: RootId,
) -> Result<(), RootedError> {
    if no_promise && context.is_callable_rooted(promise)? {
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_VALUE,
            "The argument 'trackPromises' must not be false when promiseResolve is enabled. Received false",
        ));
    }
    Ok(())
}
