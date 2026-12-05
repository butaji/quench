//! The classes the watchers present (`FSWatcher`, `FSEvent`, `StatWatcher`, the recursive
//! `FSWatcher`) and the adapters that route their methods to the host operations, which
//! take the receiver as their first argument.

use crate::modules::js::{Context, Outcome, get, put};
use quench_runtime::{RootId, RootedError};

#[path = "facade/recursive_class.rs"]
mod recursive_class;
use recursive_class::recursive_api;
pub(crate) use recursive_class::{construct_recursive_watcher, recursive_method};

/// The values a function's data array holds.
fn data(c: &mut Context<'_>) -> Result<Vec<RootId>, RootedError> {
    let data = c.host_function_data()?;
    c.array_like_values_rooted(data)
}

/// `native(this, ...bound, ...args)`: a method over a host operation taking its receiver.
pub(crate) fn receiver_call(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let values = data(c)?;
    let mut forwarded = vec![this];
    forwarded.extend_from_slice(&values[1..]);
    forwarded.extend_from_slice(args);
    let undefined = c.undefined();
    c.call_rooted(values[0], undefined, &forwarded)
}

/// `native(...bound, ...args)`.
pub(crate) fn bound_call(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let values = data(c)?;
    let mut forwarded = values[1..].to_vec();
    forwarded.extend_from_slice(args);
    let undefined = c.undefined();
    c.call_rooted(values[0], undefined, &forwarded)
}

fn bound(c: &mut Context<'_>, native: RootId, values: &[RootId], name: &str) -> Outcome {
    let mut captured = vec![native];
    captured.extend_from_slice(values);
    let environment = c.array_rooted(&captured)?;
    c.host_function_named_with_data(
        crate::host::shared_vm::operation!("fsWatchBoundCall"),
        name,
        environment,
    )
}

/// `(...values) => (...args) => native(...values, ...args)`: a callback factory.
pub(crate) fn bind(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let native = c.host_function_data()?;
    bound(c, native, args, "")
}

/// `(...values) => ({ next: () => next(...values), return: () => finish(...values),
/// [Symbol.asyncIterator]() { return this; } })`.
pub(crate) fn make_iterator(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let values = data(c)?;
    let iterator = c.object_rooted()?;
    for (name, native) in [("next", values[0]), ("return", values[1])] {
        let function = bound(c, native, args, name)?;
        put(c, iterator, name, function)?;
    }
    let key = crate::modules::fs_shared_vm::classes::well_known_symbol(
        c,
        "asyncIterator",
        "Symbol.asyncIterator",
    )?;
    let identity = c.host_function_named(
        crate::host::shared_vm::operation!("fsDirIteratorSelf"),
        "[Symbol.asyncIterator]",
    )?;
    c.set_property_rooted(iterator, key, identity, iterator)?;
    Ok(iterator)
}

/// A method `key` on `prototype` running `native(this, ...bound, ...args)`.
fn receiver_method(
    c: &mut Context<'_>,
    prototype: RootId,
    key: &str,
    native: quench_runtime::HostFunctionId,
    bound: &[RootId],
) -> Result<(), RootedError> {
    let native = c.host_function(native)?;
    let mut captured = vec![native];
    captured.extend_from_slice(bound);
    let environment = c.array_rooted(&captured)?;
    let method = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("fsWatchReceiverCall"),
        key,
        environment,
    )?;
    put(c, prototype, key, method)
}

/// `ref` and `unref` on `prototype`: `native(this, true)` and `native(this, false)`.
fn ref_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    native: quench_runtime::HostFunctionId,
    yes: RootId,
    no: RootId,
) -> Result<(), RootedError> {
    receiver_method(c, prototype, "ref", native, &[yes])?;
    receiver_method(c, prototype, "unref", native, &[no])
}

/// A constructor whose instances are `EventEmitter`s, with its prototype.
fn emitter_class(
    c: &mut Context<'_>,
    construct: quench_runtime::HostFunctionId,
    name: &str,
) -> Result<(RootId, RootId), RootedError> {
    let global = c.global_root()?;
    let emitter = get(c, global, "__nodeEventEmitter")?;
    let class = c.host_constructor_named(construct, name)?;
    let prototype = get(c, class, "prototype")?;
    let parent = get(c, emitter, "prototype")?;
    c.set_prototype_rooted(prototype, parent)?;
    c.set_prototype_rooted(class, emitter)?;
    Ok((class, prototype))
}

/// `EventEmitter.call(this)`, then `this[name] = null` for each of `fields`.
fn initialize_emitter(
    c: &mut Context<'_>,
    this: RootId,
    fields: &[&str],
) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let emitter = get(c, global, "__nodeEventEmitter")?;
    c.call_rooted(emitter, this, &[])?;
    let null = c.null();
    for name in fields {
        put(c, this, name, null)?;
    }
    Ok(())
}

/// `function FSWatcher() { EventEmitter.call(this); this._handle = null; this._ignoreMatcher = null; }`
pub(crate) fn construct_watcher(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    initialize_emitter(c, this, &["_handle", "_ignoreMatcher"])?;
    Ok(c.undefined())
}

/// `function FSEvent() {}`
pub(crate) fn construct_event(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Ok(c.undefined())
}

/// `function StatWatcher() { EventEmitter.call(this); this._handle = null; }`
pub(crate) fn construct_stat_watcher(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    initialize_emitter(c, this, &["_handle"])?;
    Ok(c.undefined())
}

/// The watch API the watchers read their classes and helpers from.
pub(crate) fn watch_api(c: &mut Context<'_>) -> Outcome {
    let api = c.object_rooted()?;
    let (watcher, prototype) = emitter_class(
        c,
        crate::host::shared_vm::operation!("fsWatcherConstruct"),
        "FSWatcher",
    )?;
    let yes = c.boolean(true);
    let no = c.boolean(false);
    receiver_method(
        c,
        prototype,
        "close",
        crate::host::shared_vm::operation!("fsWatchClose"),
        &[],
    )?;
    ref_methods(
        c,
        prototype,
        crate::host::shared_vm::operation!("fsWatchRef"),
        yes,
        no,
    )?;
    put(c, api, "FSWatcher", watcher)?;
    event_class(c, api, yes, no)?;
    let watch = c.host_function_named(crate::host::shared_vm::operation!("fsWatch"), "watch")?;
    put(c, api, "watch", watch)?;
    let recursive = recursive_api(c)?;
    put(c, api, "recursive", recursive)?;
    let promise = promise_api(c)?;
    put(c, api, "promise", promise)?;
    Ok(api)
}

/// `FSEvent`: a constructor whose prototype carries the handle methods and `initialized`.
fn event_class(
    c: &mut Context<'_>,
    api: RootId,
    yes: RootId,
    no: RootId,
) -> Result<(), RootedError> {
    let event = c.host_constructor_named(
        crate::host::shared_vm::operation!("fsEventConstruct"),
        "FSEvent",
    )?;
    let prototype = get(c, event, "prototype")?;
    receiver_method(
        c,
        prototype,
        "close",
        crate::host::shared_vm::operation!("fsWatchHandleClose"),
        &[],
    )?;
    ref_methods(
        c,
        prototype,
        crate::host::shared_vm::operation!("fsWatchHandleRef"),
        yes,
        no,
    )?;
    receiver_method(
        c,
        prototype,
        "hasRef",
        crate::host::shared_vm::operation!("fsWatchHandleHasRef"),
        &[],
    )?;
    handle_initialized(c, prototype)?;
    put(c, api, "FSEvent", event)
}

/// The `initialized` accessor: `fsWatchHandleInitialized` run on the receiver.
fn handle_initialized(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let native = c.host_function(crate::host::shared_vm::operation!(
        "fsWatchHandleInitialized"
    ))?;
    let environment = c.array_rooted(&[native])?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("fsWatchReceiverCall"),
        "get initialized",
        environment,
    )?;
    crate::modules::fs_shared_vm::classes::accessor(
        c,
        prototype,
        "initialized",
        getter,
        None,
        false,
    )
}

/// `makeIterator` over the `next` and `finish` host operations.
fn make_iterator_function(
    c: &mut Context<'_>,
    next: quench_runtime::HostFunctionId,
    finish: quench_runtime::HostFunctionId,
) -> Result<RootId, RootedError> {
    let next = c.host_function(next)?;
    let finish = c.host_function(finish)?;
    let natives = c.array_rooted(&[next, finish])?;
    c.host_function_with_data(
        crate::host::shared_vm::operation!("fsWatchMakeIterator"),
        natives,
    )
}

/// The `Map` methods and the `path` functions the recursive watcher reads from the API.

fn promise_api(c: &mut Context<'_>) -> Outcome {
    let api = c.object_rooted()?;
    let global = c.global_root()?;
    let promise = get(c, global, "Promise")?;
    put(c, api, "PromiseConstructor", promise)?;
    let array = get(c, global, "Array")?;
    let array_prototype = get(c, array, "prototype")?;
    for name in ["push", "shift"] {
        let function = get(c, array_prototype, name)?;
        put(c, api, name, function)?;
    }
    let error = get(c, global, "Error")?;
    let abort = c.host_constructor_named(
        crate::host::shared_vm::operation!("fsEventConstruct"),
        "AbortError",
    )?;
    let prototype = get(c, abort, "prototype")?;
    let parent = get(c, error, "prototype")?;
    c.set_prototype_rooted(prototype, parent)?;
    c.set_prototype_rooted(abort, error)?;
    put(c, api, "AbortError", abort)?;
    let make_iterator = make_iterator_function(
        c,
        crate::host::shared_vm::operation!("fsPromiseWatchNext"),
        crate::host::shared_vm::operation!("fsPromiseWatchReturn"),
    )?;
    put(c, api, "makeIterator", make_iterator)?;
    Ok(api)
}

/// The stat-watcher API: `StatWatcher`, `watchFile` and `unwatchFile`.
pub(crate) fn stat_watch_api(c: &mut Context<'_>) -> Outcome {
    let api = c.object_rooted()?;
    let (watcher, prototype) = emitter_class(
        c,
        crate::host::shared_vm::operation!("fsStatWatcherConstruct"),
        "StatWatcher",
    )?;
    let start =
        c.host_function_named(crate::host::shared_vm::operation!("fsWatchNoop"), "start")?;
    put(c, prototype, "start", start)?;
    let yes = c.boolean(true);
    let no = c.boolean(false);
    stat_watcher_methods(c, prototype, yes, no)?;
    put(c, api, "StatWatcher", watcher)?;
    let watch = c.host_function_named(
        crate::host::shared_vm::operation!("fsStatWatch"),
        "watchFile",
    )?;
    put(c, api, "watchFile", watch)?;
    let unwatch = c.host_function_named(
        crate::host::shared_vm::operation!("fsStatUnwatch"),
        "unwatchFile",
    )?;
    put(c, api, "unwatchFile", unwatch)?;
    Ok(api)
}

/// `StatWatcher.prototype.stop`, `ref` and `unref`.
fn stat_watcher_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    yes: RootId,
    no: RootId,
) -> Result<(), RootedError> {
    receiver_method(
        c,
        prototype,
        "stop",
        crate::host::shared_vm::operation!("fsStatWatchStop"),
        &[],
    )?;
    ref_methods(
        c,
        prototype,
        crate::host::shared_vm::operation!("fsStatWatchRef"),
        yes,
        no,
    )
}

pub(crate) fn noop(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Ok(c.undefined())
}
