//! The hot object (`module.hot`, `import.meta.hot`): its methods, its data, and the
//! registrations its accepting modules leave behind.

use super::graph::{with_state, HmrState};
use super::object::{
    append, release, set, set_bool, throw_type_error, ACCEPT_CALLBACKS, DECLINED,
    DEPENDENCY_ACCEPTS, DISPOSE_CALLBACKS, INVALIDATED, REGISTRATION_CALLBACK,
    REGISTRATION_DEPENDENCIES, REGISTRATION_EXPECTS_ARRAY, SELF_ACCEPTED,
};
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::js::{is_undefined, node_host, Context};
use quench_runtime::{RootId, RootedError};

/// The hot object's methods and the host operations behind them.
const HOT_METHODS: [(&str, MarkedOperation); 4] = [
    ("accept", marked_operation!("hmrHotAccept")),
    ("dispose", marked_operation!("hmrHotDispose")),
    ("decline", marked_operation!("hmrHotDecline")),
    ("invalidate", marked_operation!("hmrHotInvalidate")),
];

/// A hot object (`module.hot`, `import.meta.hot`) for the module named `id`.
pub(crate) fn create_hot(context: &mut Context<'_>, id: &str) -> Result<RootId, RootedError> {
    let hot = context.object_rooted()?;
    let data = context.object_rooted()?;
    set(context, hot, "data", data, true)?;
    let id = context.string_rooted(id);
    set(context, hot, "id", id, true)?;
    set_bool(context, hot, "active", true, true)?;
    for flag in [SELF_ACCEPTED, DECLINED, INVALIDATED] {
        set_bool(context, hot, flag, false, false)?;
    }
    for list in [ACCEPT_CALLBACKS, DEPENDENCY_ACCEPTS, DISPOSE_CALLBACKS] {
        let values = context.array_rooted(&[])?;
        set(context, hot, list, values, false)?;
    }
    for (name, operation) in HOT_METHODS {
        let method = context.host_function_named_with_data(operation.id(), name, hot)?;
        set(context, hot, name, method, true)?;
    }
    Ok(hot)
}

/// `hot.accept()`, `hot.accept(callback)`, `hot.accept(dependency | dependencies, callback?)`.
pub(crate) fn hot_accept(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let hot = context.host_function_data()?;
    let Some(first) = args
        .first()
        .copied()
        .filter(|first| !is_undefined(context, *first))
    else {
        accept_self(context, hot, None)?;
        return Ok(context.undefined());
    };
    if context.is_callable_rooted(first)? {
        accept_self(context, hot, Some(first))?;
        return Ok(context.undefined());
    }
    let callback = args.get(1).copied().unwrap_or_else(|| context.undefined());
    accept_dependencies(context, hot, first, callback)?;
    Ok(context.undefined())
}

/// The module accepts its own updates, with `callback` among the callbacks that run then.
fn accept_self(
    context: &mut Context<'_>,
    hot: RootId,
    callback: Option<RootId>,
) -> Result<(), RootedError> {
    set_bool(context, hot, SELF_ACCEPTED, true, false)?;
    match callback {
        Some(callback) => append(context, hot, ACCEPT_CALLBACKS, callback),
        None => Ok(()),
    }
}

/// `hot.accept(dependency | dependencies, callback)`: the importer's update of the named
/// dependencies runs `callback` with their new namespace.
fn accept_dependencies(
    context: &mut Context<'_>,
    hot: RootId,
    first: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let expects_array = context.is_array_rooted(first)?;
    let dependencies = if expects_array {
        context.array_like_values_rooted(first)?
    } else {
        vec![first]
    };
    check_dependencies(context, &dependencies)?;
    check_callback(context, callback)?;
    register_dependencies(context, hot, &dependencies, callback, expects_array)
}

/// Each named dependency must be a string.
fn check_dependencies(
    context: &mut Context<'_>,
    dependencies: &[RootId],
) -> Result<(), RootedError> {
    for dependency in dependencies {
        if context.string_text(*dependency)?.is_none() {
            return Err(throw_type_error(
                context,
                "hot.accept expects a callback, a dependency, or an array of dependencies",
            )?);
        }
    }
    Ok(())
}

/// The callback, when given, must be a function.
fn check_callback(context: &mut Context<'_>, callback: RootId) -> Result<(), RootedError> {
    if !is_undefined(context, callback) && !context.is_callable_rooted(callback)? {
        return Err(throw_type_error(
            context,
            "hot.accept callback must be a function",
        )?);
    }
    Ok(())
}

/// Records one `hot.accept(dependencies, callback)` registration on the hot object.
fn register_dependencies(
    context: &mut Context<'_>,
    hot: RootId,
    dependencies: &[RootId],
    callback: RootId,
    expects_array: bool,
) -> Result<(), RootedError> {
    let registration = context.object_rooted()?;
    let dependencies = context.array_rooted(dependencies)?;
    set(
        context,
        registration,
        REGISTRATION_DEPENDENCIES,
        dependencies,
        false,
    )?;
    set(
        context,
        registration,
        REGISTRATION_CALLBACK,
        callback,
        false,
    )?;
    set_bool(
        context,
        registration,
        REGISTRATION_EXPECTS_ARRAY,
        expects_array,
        false,
    )?;
    append(context, hot, DEPENDENCY_ACCEPTS, registration)
}

pub(crate) fn hot_dispose(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = args.first().copied().unwrap_or_else(|| context.undefined());
    if !context.is_callable_rooted(callback)? {
        return Err(throw_type_error(context, "hot.dispose expects a callback")?);
    }
    let hot = context.host_function_data()?;
    append(context, hot, DISPOSE_CALLBACKS, callback)?;
    Ok(context.undefined())
}

pub(crate) fn hot_decline(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_hot_flag(context, DECLINED)
}

pub(crate) fn hot_invalidate(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_hot_flag(context, INVALIDATED)
}

/// Sets the hot record's `key` flag to true.
fn set_hot_flag(context: &mut Context<'_>, key: &str) -> Result<RootId, RootedError> {
    let hot = context.host_function_data()?;
    set_bool(context, hot, key, true, false)?;
    Ok(context.undefined())
}

fn data(context: &mut Context<'_>, hot: RootId) -> Result<RootId, RootedError> {
    context.get_named_property_rooted(hot, quench_runtime::static_name!("data"))
}

pub(crate) fn set_data(
    context: &mut Context<'_>,
    hot: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    set(context, hot, "data", data, true)
}

pub(crate) fn set_active(
    context: &mut Context<'_>,
    hot: RootId,
    active: bool,
) -> Result<(), RootedError> {
    set_bool(context, hot, "active", active, true)
}

/// Run `hot`'s dispose callbacks with its `data`, which the replacement then receives.
pub(crate) fn dispose(context: &mut Context<'_>, hot: RootId) -> Result<RootId, RootedError> {
    let data = data(context, hot)?;
    let callbacks = context.get_named_property_rooted(hot, DISPOSE_CALLBACKS)?;
    let receiver = context.undefined();
    for callback in context.array_like_values_rooted(callbacks)? {
        let result = context.call_rooted(callback, receiver, &[data])?;
        context.release_root(result);
    }
    Ok(data)
}

/// `import.meta.hot` for an application module (`Host::initialize_import_meta`).
pub(crate) fn initialize_import_meta(
    context: &mut Context<'_>,
    source_name: &str,
    import_meta: RootId,
) -> Result<(), RootedError> {
    let (_, path) = crate::host::shared_vm::referrer_location(source_name)
        .map_err(|error| RootedError::host(error.message))?;
    let path = node_host(context).real_path(path);
    if !HmrState::watches(&path) {
        return Ok(());
    }
    let hot = create_hot(context, source_name)?;
    let data = with_state(context, |state| {
        state.record_source_name(&path, source_name);
        state.replace_carried_data(&path, None)
    });
    if let Some(data) = data {
        let applied = set_data(context, hot, data);
        context.release_root(data);
        applied?;
    }
    set(context, import_meta, "hot", hot, true)?;
    let retained = context.retain(hot)?;
    let previous = with_state(context, |state| {
        state.replace_esm_hot(&path, Some(retained))
    });
    release(context, previous);
    Ok(())
}
