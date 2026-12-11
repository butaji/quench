//! Global bindings of the CommonJS host: lazy globals, replaceable globals, web globals, `process.release`, `console`, and the builtin export values.

use super::*;

/// Node's replaceable lazy globals (`defineReplaceableLazyAttribute`), each `(property,
/// module, export, enumerable)`: an accessor that loads the module on first read. The
/// `performance` global and the timeline classes, from `perf_hooks`.
pub(super) const REPLACEABLE_LAZY_GLOBALS: &[(&str, &str, &str, bool)] = &[
    ("performance", "perf_hooks", "performance", true),
    ("PerformanceEntry", "perf_hooks", "PerformanceEntry", false),
    ("PerformanceMark", "perf_hooks", "PerformanceMark", false),
    (
        "PerformanceMeasure",
        "perf_hooks",
        "PerformanceMeasure",
        false,
    ),
    (
        "PerformanceObserver",
        "perf_hooks",
        "PerformanceObserver",
        false,
    ),
    (
        "PerformanceObserverEntryList",
        "perf_hooks",
        "PerformanceObserverEntryList",
        false,
    ),
    (
        "PerformanceResourceTiming",
        "perf_hooks",
        "PerformanceResourceTiming",
        false,
    ),
];

/// Each replaceable lazy global and the module it loads: an image links the builder of one
/// its program can read, which the getter reaches only by name (`aot::cli`).
pub(crate) fn replaceable_lazy_global_modules() -> impl Iterator<Item = (&'static str, &'static str)>
{
    REPLACEABLE_LAZY_GLOBALS
        .iter()
        .map(|&(name, module, _, _)| (name, module))
}

pub(super) fn install_performance_global(context: &mut Context<'_>) -> Result<(), RootedError> {
    for &(name, module, export, enumerable) in REPLACEABLE_LAZY_GLOBALS {
        install_lazy_global(context, name, module, export, enumerable)?;
    }
    Ok(())
}

/// The globals each web polyfill defines, in definition order. They are lazy data properties
/// (as in Node), so a polyfill is evaluated only when script first observes one of its globals.
/// A member materializes writable, so a polyfill defining one read-only says so explicitly.
pub(crate) const WEB_STREAM_GLOBALS: &[&str] = &crate::modules::webstreams_shared_vm::GLOBALS;
// Blob/File are independent of Fetch. Importing buffer must not recursively
// load undici while the public Buffer binding is still being initialized.
pub(crate) const WEB_API_GLOBALS: &[&str] = &crate::modules::blob_shared_vm::GLOBALS;
/// The Fetch globals, and `MessageEvent`, which the same initializer defines.
pub(crate) const FETCH_API_GLOBALS: &[&str] = &[
    crate::modules::fetch_shared_vm::GLOBALS[0],
    crate::modules::fetch_shared_vm::GLOBALS[1],
    crate::modules::fetch_shared_vm::GLOBALS[2],
    crate::modules::fetch_shared_vm::GLOBALS[3],
    "MessageEvent",
];

pub(super) fn install_shared_web_globals(context: &mut Context<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    for (operation, names) in [
        (
            crate::host::shared_vm::marked_operation!("webStreamsInitialize"),
            WEB_STREAM_GLOBALS,
        ),
        (
            crate::host::shared_vm::marked_operation!("webApisInitialize"),
            WEB_API_GLOBALS,
        ),
        (
            crate::host::shared_vm::marked_operation!("webFetchInitialize"),
            FETCH_API_GLOBALS,
        ),
        (
            crate::host::shared_vm::marked_operation!("webSocketInitialize"),
            &["WebSocket"],
        ),
    ] {
        let names: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| web_global_enabled(context, name))
            .collect();
        let initializer = context.host_function(operation.id())?;
        context.define_lazy_data_properties_rooted(global, &names, false, initializer)?;
        context.release_root(initializer);
    }
    // `fetch`, enumerable as in Node, is built on its first read, as Node loads undici then.
    let initializer = context.host_function(crate::host::shared_vm::operation!(
        "webFetchFunctionInitialize"
    ))?;
    context.define_lazy_data_properties_rooted(global, &["fetch"], true, initializer)?;
    context.release_root(initializer);
    Ok(())
}

/// The WebSocket globals Node installs only under `--experimental-websocket`, on by default.
pub(super) const WEBSOCKET_GLOBALS: [&str; 2] = ["WebSocket", "CloseEvent"];

/// Whether the process's options expose the web global `name` (Node's bootstrap gates the
/// WebSocket family on `--experimental-websocket`).
pub(super) fn web_global_enabled(context: &mut Context<'_>, name: &str) -> bool {
    !WEBSOCKET_GLOBALS.contains(&name)
        || node_state(context)
            .borrow()
            .config
            .cli
            .enabled("--experimental-websocket")
}

/// `process.release`'s key and its members (`process.release.name` is Node's runtime name).
pub(super) const PROCESS_RELEASE: &str = "release";
pub(crate) const RELEASE_MEMBERS: [(&str, &str); 3] =
    [("name", "node"), ("sourceUrl", ""), ("headersUrl", "")];

/// Defines `process.release`.
pub(in crate::host::shared_vm) fn initialize_process_release(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let process_key = context.string_rooted("process");
    let process = context.get_property_rooted(global, process_key)?;
    let release = context.object_rooted()?;
    for (name, value) in RELEASE_MEMBERS {
        let key = context.string_rooted(name);
        let value = context.string_rooted(value);
        context.define_data_property_rooted(release, key, value, true, true, true)?;
    }
    let key = context.string_rooted(PROCESS_RELEASE);
    context.define_data_property_rooted(process, key, release, true, true, true)?;
    Ok(context.undefined())
}

/// Defines the global `console` (`console_shared_vm::facade`).
pub(crate) fn initialize_console_global(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let console = crate::modules::console_shared_vm::facade(context)?;
    let global = context.global_root()?;
    let key = context.string_rooted("console");
    context.define_data_property_rooted(global, key, console, true, false, true)?;
    Ok(context.undefined())
}

/// A require capability installed only in a configured SDK module wrapper.
/// Public module.filename mutation cannot grant access to the timer adapter.
/// The private global through which a builtin's ESM facade reads its exports.
pub(crate) const BUILTIN_EXPORT_VALUES: &str = "\0quench:builtinExportValues";

/// The values of a builtin module's named exports (`args`: the module and the export names),
/// aligned with the names. As lib/internal/bootstrap/realm.js `syncExports` does, each is read
/// with `getOwn` (absent own property: `undefined`), in the order the module lists its own
/// enumerable keys, then the names it does not list.
/// Argument position of the export names, after the module.
const EXPORT_NAMES_ARGUMENT: usize = 1;
/// Argument position of the lazy-member listener, after the names.
const EXPORT_LISTENER_ARGUMENT: usize = 2;

pub(crate) fn builtin_export_values(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let module = args.first().copied().unwrap_or(undefined);
    let names = args
        .get(EXPORT_NAMES_ARGUMENT)
        .copied()
        .unwrap_or(undefined);
    let listener = args
        .get(EXPORT_LISTENER_ARGUMENT)
        .copied()
        .unwrap_or(undefined);
    let wanted = wanted_export_names(context, names)?;
    let mut values: Vec<Option<RootId>> = vec![None; wanted.len()];
    read_listed_exports(context, module, listener, &wanted, &mut values)?;
    read_unlisted_exports(context, module, listener, &wanted, &mut values)?;
    let values = values
        .into_iter()
        .map(|value| value.unwrap_or(undefined))
        .collect::<Vec<_>>();
    context.array_rooted(&values)
}

/// The export names the caller asked for, as text, in its order.
fn wanted_export_names(
    context: &mut Context<'_>,
    names: RootId,
) -> Result<Vec<String>, RootedError> {
    let count = get(context, names, "length")?;
    let count = context.to_number(count)? as usize;
    let mut wanted = Vec::with_capacity(count);
    for index in 0..count {
        let name = get(context, names, &index.to_string())?;
        wanted.push(context.string_text(name)?.unwrap_or_default());
    }
    Ok(wanted)
}

/// Reads the wanted names the module lists as its own enumerable keys, in the module's key order.
fn read_listed_exports(
    context: &mut Context<'_>,
    module: RootId,
    listener: RootId,
    wanted: &[String],
    values: &mut [Option<RootId>],
) -> Result<(), RootedError> {
    // A pending lazy member stays pending: the facade binds its pending value, which
    // resolves on first read, and `listener` receives the member's value when it materializes.
    for key in context.enumerable_own_keys_rooted(module, false, false)? {
        let Some(text) = context.string_text(key)? else {
            continue;
        };
        if let Some(index) = wanted.iter().position(|name| *name == text) {
            values[index] = Some(
                match context.pending_lazy_data_property_rooted(
                    module,
                    key,
                    listener,
                    index as u32,
                )? {
                    Some(pending) => pending,
                    None => context.get_property_rooted(module, key)?,
                },
            );
        }
    }
    Ok(())
}

/// Reads the wanted names the module does not list: pending lazy members, else the own property
/// (`undefined` when absent), in the order they were asked for.
fn read_unlisted_exports(
    context: &mut Context<'_>,
    module: RootId,
    listener: RootId,
    wanted: &[String],
    values: &mut [Option<RootId>],
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    for (index, name) in wanted.iter().enumerate() {
        if values[index].is_some() {
            continue;
        }
        let key = context.string_rooted(name);
        if let Some(pending) =
            context.pending_lazy_data_property_rooted(module, key, listener, index as u32)?
        {
            values[index] = Some(pending);
            continue;
        }
        let descriptor = context.own_property_descriptor_rooted(module, key)?;
        let own = !context
            .rooted_value(descriptor)
            .is_some_and(|value| value.is_undefined());
        values[index] = Some(if own {
            context.get_property_rooted(module, key)?
        } else {
            undefined
        });
    }
    Ok(())
}

/// The web and timer globals Node defines enumerable (`fetch` is defined so, lazily).
pub(super) const ENUMERABLE_GLOBALS: &[&str] = &[
    "queueMicrotask",
    "clearImmediate",
    "clearInterval",
    "clearTimeout",
    "setImmediate",
    "setInterval",
    "setTimeout",
    "structuredClone",
    "crypto",
    "performance",
];

/// Node's global descriptors: `ENUMERABLE_GLOBALS` enumerable, a `navigator` getter, and
/// `globalThis[Symbol.toStringTag]` as `'global'`.
pub(super) fn install_global_descriptors(context: &mut Context<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let yes = context.boolean(true);
    for name in ENUMERABLE_GLOBALS {
        let key = context.string_rooted(name);
        let descriptor = context.own_property_descriptor_rooted(global, key)?;
        if !context.is_object_rooted(descriptor)? {
            continue;
        }
        let enumerable = get(context, descriptor, "enumerable")?;
        if !context.truthy_rooted(enumerable)? {
            set(context, descriptor, "enumerable", yes)?;
            context.define_property_descriptor_rooted(global, key, descriptor)?;
        }
    }
    let key = context.string_rooted("navigator");
    let existing = context.own_property_descriptor_rooted(global, key)?;
    if !context.is_object_rooted(existing)? {
        let getter = context.host_function_named(
            crate::host::shared_vm::operation!("navigatorGet"),
            "get navigator",
        )?;
        let descriptor = context.null_object_rooted()?;
        set(context, descriptor, "get", getter)?;
        set(context, descriptor, "enumerable", yes)?;
        set(context, descriptor, "configurable", yes)?;
        context.define_property_descriptor_rooted(global, key, descriptor)?;
    }
    let symbol = get(context, global, "Symbol")?;
    let tag = get(context, symbol, "toStringTag")?;
    let own = context.own_property_descriptor_rooted(global, tag)?;
    if !context.is_object_rooted(own)? {
        let value = context.string_rooted("global");
        context.define_data_property_rooted(global, tag, value, false, false, true)?;
    }
    Ok(())
}

/// `navigator`'s getter: one object whose `userAgent` names the Node major version.
pub(crate) fn navigator_get(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    const CACHE: &str = "\0builtin:navigator";
    let shared = node_state(context);
    if let Some(navigator) = shared.borrow().apis.builtin_cache.get(CACHE).copied() {
        return Ok(navigator);
    }
    let major = crate::modules::process_state::NODE_VERSION
        .split('.')
        .next()
        .unwrap_or_default();
    let navigator = context.object_rooted()?;
    let agent = context.string_rooted(&format!("Node.js/{major}"));
    set(context, navigator, "userAgent", agent)?;
    let navigator = context.retain(navigator)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE.to_owned(), navigator);
    Ok(navigator)
}

/// A replaceable global whose getter loads `module` on first access and reads its `export`;
/// assigning it replaces the value, as Node's lazy bootstrap globals do.
pub(crate) fn install_lazy_global(
    context: &mut Context<'_>,
    name: &str,
    module: &str,
    export: &str,
    enumerable: bool,
) -> Result<(), RootedError> {
    let slot = context.null_object_rooted()?;
    let module_name = context.string_rooted(module);
    set(context, slot, "module", module_name)?;
    let export_name = context.string_rooted(export);
    set(context, slot, "export", export_name)?;
    let getter = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("lazyGlobalGet"),
        &format!("get {name}"),
        slot,
    )?;
    let setter = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("lazyGlobalSet"),
        &format!("set {name}"),
        slot,
    )?;
    let descriptor = context.null_object_rooted()?;
    set(context, descriptor, "get", getter)?;
    set(context, descriptor, "set", setter)?;
    let enumerable = context.boolean(enumerable);
    set(context, descriptor, "enumerable", enumerable)?;
    let yes = context.boolean(true);
    set(context, descriptor, "configurable", yes)?;
    let global = context.global_root()?;
    let key = context.string_rooted(name);
    context.define_property_descriptor_rooted(global, key, descriptor)?;
    Ok(())
}

/// A lazy global's getter.
pub(crate) fn lazy_global_get(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let slot = context.host_function_data()?;
    if context.has_own_property_rooted(slot, "value")? {
        return get(context, slot, "value");
    }
    let global = context.global_root()?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    let module = get(context, slot, "module")?;
    let undefined = context.undefined();
    let exports = context.call_rooted(require, undefined, &[module])?;
    let export = get(context, slot, "export")?;
    let value = context.get_property_rooted(exports, export)?;
    set(context, slot, "value", value)?;
    Ok(value)
}

/// A lazy global's setter.
pub(crate) fn lazy_global_set(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let slot = context.host_function_data()?;
    let value = match args.first() {
        Some(value) => *value,
        None => context.undefined(),
    };
    set(context, slot, "value", value)?;
    Ok(context.undefined())
}
