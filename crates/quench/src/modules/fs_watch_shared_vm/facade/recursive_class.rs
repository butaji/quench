//! The recursive `FSWatcher` class: its construction, its methods routed to the recursive host
//! operations, and the API object the recursive watcher module reads from.

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::js::{arg, is_undefined, node_state};

/// The recursive watcher's private state.
fn recursive_state(c: &mut Context<'_>, this: RootId) -> Outcome {
    let key = state_key(c)?;
    c.get_property_rooted(this, key)
}

fn state_key(c: &mut Context<'_>) -> Outcome {
    const KEY: &str = "\0fs:recursiveWatcherState";
    let shared = node_state(c);
    if let Some(symbol) = shared.borrow().apis.builtin_cache.get(KEY).copied() {
        return Ok(symbol);
    }
    let symbol = c.private_symbol_rooted(Some("#state"));
    let retained = c.retain(symbol)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(KEY.to_owned(), retained);
    Ok(symbol)
}

/// `class FSWatcher extends EventEmitter { constructor(options = {}) { super(); this.#state = initialize(options); } }`
pub(crate) fn construct_recursive_watcher(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    initialize_emitter(c, this, &[])?;
    let options = arg(c, args, 0);
    let options = if is_undefined(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    let undefined = c.undefined();
    let state =
        crate::modules::fs_watch_shared_vm::recursive::initialize(c, undefined, &[options])?;
    let key = state_key(c)?;
    c.set_property_rooted(this, key, state, this)?;
    Ok(c.undefined())
}

/// The first data slot of a recursive method's bound arguments: the native and the receiver flag
/// come before it.
const FORWARDED_DATA_START: usize = 2;

/// A recursive watcher method: `native(this, this.#state, ...args)`, or without the
/// receiver `native(this.#state, ...bound)`.
pub(crate) fn recursive_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let values = data(c)?;
    let with_receiver = c.truthy_rooted(values[1])?;
    let state = recursive_state(c, this)?;
    let mut forwarded = if with_receiver {
        vec![this, state]
    } else {
        vec![state]
    };
    forwarded.extend_from_slice(&values[FORWARDED_DATA_START..]);
    forwarded.extend_from_slice(args);
    let undefined = c.undefined();
    c.call_rooted(values[0], undefined, &forwarded)
}

pub(super) fn recursive_api(c: &mut Context<'_>) -> Outcome {
    let api = c.object_rooted()?;
    let (watcher, prototype) =
        emitter_class(c, operation!("fsRecursiveWatcherConstruct"), "FSWatcher")?;
    let start = c.symbol_rooted(Some("kFSWatchStart"));
    let iterator = crate::modules::fs_shared_vm::classes::well_known_symbol(
        c,
        "asyncIterator",
        "Symbol.asyncIterator",
    )?;
    let yes = c.boolean(true);
    let no = c.boolean(false);
    install_recursive_methods(c, prototype, start, iterator, yes, no)?;
    put(c, api, "FSWatcher", watcher)?;
    put(c, api, "startSymbol", start)?;
    recursive_bridges(c, api)?;
    map_and_path_functions(c, api)?;
    Ok(api)
}

/// The recursive watcher's methods: `(key, native, receiver argument, bound argument)`.
fn recursive_method_table(
    c: &mut Context<'_>,
    start: RootId,
    iterator: RootId,
    yes: RootId,
    no: RootId,
) -> [(
    RootId,
    quench_runtime::HostFunctionId,
    RootId,
    Option<RootId>,
); 5] {
    [
        (start, operation!("fsRecursiveStart"), yes, None),
        (
            c.string_rooted("close"),
            operation!("fsRecursiveClose"),
            yes,
            None,
        ),
        (
            c.string_rooted("ref"),
            operation!("fsRecursiveRef"),
            no,
            Some(yes),
        ),
        (
            c.string_rooted("unref"),
            operation!("fsRecursiveRef"),
            no,
            Some(no),
        ),
        (iterator, operation!("fsRecursiveIterate"), yes, None),
    ]
}

/// Installs each recursive watcher method on `prototype` as a `fsRecursiveMethod` closure.
fn install_recursive_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    start: RootId,
    iterator: RootId,
    yes: RootId,
    no: RootId,
) -> Result<(), RootedError> {
    for (key, native, with_receiver, bound) in recursive_method_table(c, start, iterator, yes, no) {
        let native = c.host_function(native)?;
        let mut captured = vec![native, with_receiver];
        captured.extend(bound);
        let environment = c.array_rooted(&captured)?;
        let method = c.host_function_with_data(operation!("fsRecursiveMethod"), environment)?;
        c.set_property_rooted(prototype, key, method, prototype)?;
    }
    Ok(())
}

/// `makeCallback` and `makeIterator` of the recursive watcher.
fn recursive_bridges(c: &mut Context<'_>, api: RootId) -> Result<(), RootedError> {
    let notify = c.host_function(operation!("fsRecursiveNotify"))?;
    let make_callback = c.host_function_with_data(operation!("fsWatchBind"), notify)?;
    put(c, api, "makeCallback", make_callback)?;
    let make_iterator = make_iterator_function(
        c,
        operation!("fsRecursiveNext"),
        operation!("fsRecursiveReturn"),
    )?;
    put(c, api, "makeIterator", make_iterator)
}

fn map_and_path_functions(c: &mut Context<'_>, api: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let map = get(c, global, "Map")?;
    put(c, api, "MapConstructor", map)?;
    let map_prototype = get(c, map, "prototype")?;
    for (name, method) in [
        ("mapGet", "get"),
        ("mapSet", "set"),
        ("mapDelete", "delete"),
    ] {
        let function = get(c, map_prototype, method)?;
        put(c, api, name, function)?;
    }
    let path = crate::modules::path_shared_vm::module(c)?;
    for name in ["resolve", "join", "relative", "basename"] {
        let function = get(c, path, name)?;
        put(c, api, name, function)?;
    }
    Ok(())
}
