//! Recursive watch policy composes the canonical public per-path watcher.
//! Private class data owns the tree in the VM heap, so callback cycles are GC-visible.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::boolean_option;
use crate::modules::js::{THIRD_ARGUMENT, get, is_nullish};
use quench_runtime::{BuiltinData, NativeContext, RootId, RootedError};
pub(crate) mod iterator;
mod notify;
mod tree;

pub(crate) use notify::notify;
use tree::{close_child, emit, relative, unwatch_tree, watch_file, watch_folder};

fn api(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    super::sub_api(context, "recursive")
}
fn operation(
    context: &mut NativeContext<'_>,
    name: &str,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    super::call_sub_api(context, "recursive", name, receiver, args)
}
fn fs_call(
    context: &mut NativeContext<'_>,
    name: &str,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let fs = crate::host::shared_vm::commonjs::fs_module(context)?;
    let function = get(context, fs, name)?;
    let undefined = context.undefined();
    context.call_rooted(function, undefined, args)
}
fn map_get(
    context: &mut NativeContext<'_>,
    data: RootId,
    key: RootId,
) -> Result<RootId, RootedError> {
    let map = get(context, data, "files")?;
    operation(context, "mapGet", map, &[key])
}
fn map_set(
    context: &mut NativeContext<'_>,
    data: RootId,
    key: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let map = get(context, data, "files")?;
    operation(context, "mapSet", map, &[key, value])?;
    Ok(())
}
fn map_delete(
    context: &mut NativeContext<'_>,
    data: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let map = get(context, data, "files")?;
    operation(context, "mapDelete", map, &[key])?;
    Ok(())
}
fn files(
    context: &mut NativeContext<'_>,
    data: RootId,
) -> Result<Vec<(RootId, RootId)>, RootedError> {
    let map = get(context, data, "files")?;
    match context.builtin_data_rooted(map)? {
        Some(BuiltinData::Map(entries)) => Ok(entries),
        _ => Err(RootedError::host("recursive watch tree is not a Map")),
    }
}
fn closed(context: &mut NativeContext<'_>, data: RootId) -> Result<bool, RootedError> {
    let closed = get(context, data, "closed")?;
    context.truthy_rooted(closed)
}
fn method(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let method = get(context, object, name)?;
    context.call_rooted(method, object, &[])
}
fn is_enoent(context: &mut NativeContext<'_>, error: &RootedError) -> Result<bool, RootedError> {
    let Some(exception) = error.exception else {
        return Ok(false);
    };
    let code = get(context, exception, "code")?;
    Ok(context.string_text(code)?.as_deref() == Some("ENOENT"))
}
pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = args.first().copied().unwrap_or_else(|| context.undefined());
    let saved = saved_options(context, options)?;
    let ignore = get(context, saved, "ignore")?;
    let matcher = super::ignore_matcher(context, ignore)?;
    let data = context.object_rooted()?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("options"), DataValue::Capture(0)),
            Member::Data(Key::Name("matcher"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[saved, matcher],
    )?;
    let api = api(context)?;
    let constructor = get(context, api, "MapConstructor")?;
    let map = context.construct_rooted(constructor, constructor, &[])?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("files"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[map],
    )?;
    let no = context.boolean(false);
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("closed"), DataValue::Capture(0)),
            Member::Data(Key::Name("watchingFile"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[no, no],
    )?;
    let undefined = context.undefined();
    let root = operation(context, "resolve", undefined, &[])?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("rootPath"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[root],
    )?;
    Ok(data)
}

/// A copy of the watch options with `throwIfNoEntry` defaulted, validated as the recursive
/// watcher's constructor does.
fn saved_options(context: &mut NativeContext<'_>, options: RootId) -> Result<RootId, RootedError> {
    let saved = context.object_rooted()?;
    for name in [
        "persistent",
        "recursive",
        "signal",
        "encoding",
        "ignore",
        "throwIfNoEntry",
    ] {
        let value = get(context, options, name)?;
        {
            let member_key = context.string_rooted(name);
            install_members(context, saved, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[value])?;
        }
    }
    for name in ["recursive", "persistent"] {
        let value = get(context, saved, name)?;
        boolean_option(context, value, &format!("options.{name}"), true)?;
    }
    let signal = get(context, saved, "signal")?;
    crate::modules::util_shared_vm::validate_abort_signal(context, signal, "options.signal")?;
    let throw = get(context, saved, "throwIfNoEntry")?;
    boolean_option(context, throw, "options.throwIfNoEntry", true)?;
    if is_nullish(context, throw) {
        let yes = context.boolean(true);
        install_members(
            context,
            saved,
            &[
                Member::Data(Key::Name("throwIfNoEntry"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[yes],
        )?;
    }
    validate_encoding_option(context, saved)?;
    Ok(saved)
}

fn validate_encoding_option(
    context: &mut NativeContext<'_>,
    saved: RootId,
) -> Result<(), RootedError> {
    let encoding = get(context, saved, "encoding")?;
    if !is_nullish(context, encoding) && context.string_text(encoding)?.is_none() {
        let inspect = crate::modules::util_shared_vm::internal_inspect(context)?;
        let undefined = context.undefined();
        let detail = context.call_rooted(inspect, undefined, &[encoding])?;
        let detail = context.to_string(detail)?;
        let error = context.type_error_rooted(&format!(
            "The argument 'options.encoding' is invalid. Received {detail}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        return Err(context.throw(error));
    }
    Ok(())
}

pub(super) fn watch(
    context: &mut NativeContext<'_>,
    filename: RootId,
    options: RootId,
    listener: RootId,
) -> Result<RootId, RootedError> {
    let api = api(context)?;
    let constructor = get(context, api, "FSWatcher")?;
    let watcher = context.construct_rooted(constructor, constructor, &[options])?;
    let symbol = get(context, api, "startSymbol")?;
    let start = context.get_property_rooted(watcher, symbol)?;
    context.call_rooted(start, watcher, &[filename])?;
    if context.truthy_rooted(listener)? {
        let add = get(context, watcher, "addListener")?;
        let change = context.string_rooted("change");
        context.call_rooted(add, watcher, &[change, listener])?;
    }
    let signal = get(context, options, "signal")?;
    super::attach_signal(context, watcher, signal)?;
    Ok(watcher)
}

pub(crate) fn promise_watch(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let mut options = args.get(1).copied().unwrap_or_else(|| context.undefined());
    if context
        .rooted_value(options)
        .is_some_and(|value| value.is_undefined())
    {
        options = context.object_rooted()?;
    }
    check_options_object(context, options)?;
    let recursive = get(context, options, "recursive")?;
    if !is_nullish(context, recursive) {
        let recursive = get(context, options, "recursive")?;
        boolean_option(context, recursive, "options.recursive", true)?;
        let recursive = get(context, options, "recursive")?;
        if context.truthy_rooted(recursive)? {
            return recursive_async_iterator(context, filename, options);
        }
    }
    super::promise::create(context, filename, options)
}

fn check_options_object(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    if !context.is_object_rooted(options)?
        || context.is_callable_rooted(options)?
        || context.is_array_rooted(options)?
    {
        let error = crate::modules::util_shared_vm::argument_type_error(
            context, options, "options", "object",
        )?;
        return Err(crate::modules::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    }
    Ok(())
}

/// A recursive promise watch: a recursive FSWatcher, started, iterated as an async iterable.
fn recursive_async_iterator(
    context: &mut NativeContext<'_>,
    filename: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let api = api(context)?;
    let constructor = get(context, api, "FSWatcher")?;
    let watcher = context.construct_rooted(constructor, constructor, &[options])?;
    let symbol = get(context, api, "startSymbol")?;
    let start = context.get_property_rooted(watcher, symbol)?;
    context.call_rooted(start, watcher, &[filename])?;
    let global = context.global_root()?;
    let symbol = get(context, global, "Symbol")?;
    let symbol = get(context, symbol, "asyncIterator")?;
    let iterate = context.get_property_rooted(watcher, symbol)?;
    context.call_rooted(iterate, watcher, &[])
}

pub(crate) fn start(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let data = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let filename = args.get(THIRD_ARGUMENT).copied().unwrap_or_else(|| context.undefined());
    let (_, filename) = super::path(context, filename)?;
    let undefined = context.undefined();
    let filename = operation(context, "resolve", undefined, &[filename])?;
    match scan_root(context, watcher, data, filename) {
        Ok(value) => Ok(value),
        Err(error) => {
            let options = get(context, data, "options")?;
            let throw = get(context, options, "throwIfNoEntry")?;
            if context.truthy_rooted(throw)? || !is_enoent(context, &error)? {
                if let Some(exception) = error.exception {
                    install_members(
                        context,
                        exception,
                        &[
                            Member::Data(Key::Name("filename"), DataValue::Capture(0)),
                        ],
                        Attrs::ENUMERABLE,
                        &[filename],
                    )?;
                }
                let undefined = context.undefined();
                close(context, undefined, &[watcher, data])?;
                Err(error)
            } else {
                Ok(context.undefined())
            }
        }
    }
}

/// Stats the root, records what it is, and arms its file or directory watchers.
fn scan_root(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    filename: RootId,
) -> Result<RootId, RootedError> {
    let stat = fs_call(context, "statSync", &[filename])?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("rootPath"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[filename],
    )?;
    let no = context.boolean(false);
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("closed"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[no],
    )?;
    let file = method(context, stat, "isFile")?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("watchingFile"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[file],
    )?;
    watch_file(context, watcher, data, filename, false)?;
    let directory = method(context, stat, "isDirectory")?;
    if context.truthy_rooted(directory)? {
        watch_folder(context, watcher, data, filename, true)?;
    }
    Ok(context.undefined())
}

pub(crate) fn close(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let data = args.get(1).copied().unwrap_or_else(|| context.undefined());
    if closed(context, data)? {
        return Ok(context.undefined());
    }
    let yes = context.boolean(true);
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("closed"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    for (key, record) in files(context, data)? {
        close_child(context, record)?;
        map_delete(context, data, key)?;
    }
    let emit = get(context, watcher, "emit")?;
    let close = context.string_rooted("close");
    context.call_rooted(emit, watcher, &[close])?;
    Ok(context.undefined())
}
pub(crate) fn reference(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = args.first().copied().unwrap_or_else(|| context.undefined());
    let reference = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let name = if context.truthy_rooted(reference)? {
        "ref"
    } else {
        "unref"
    };
    for (_, record) in files(context, data)? {
        let child = get(context, record, "watcher")?;
        if !is_nullish(context, child) {
            method(context, child, name)?;
        }
    }
    Ok(context.undefined())
}
