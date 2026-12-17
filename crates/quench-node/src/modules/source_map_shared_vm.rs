//! Source map support (lib/internal/source_map): the support switches
//! `--enable-source-maps`, `process.setSourceMapsEnabled` and `module.setSourceMapsSupport`
//! set, the cache of the source maps loaded modules name, and `module.SourceMap`.
use super::util_shared_vm::{validate_boolean, validate_object};
use crate::host::shared_vm::{marked_operation, operation, MarkedOperation};
use crate::modules::event_target_shared_vm::{
    install_members, Attr, AttrUpdate, Attrs, DescriptorSlots, Key, Member,
};
use crate::modules::event_target_shared_vm::{Accessor, AccessorName, MethodData};
use crate::modules::host_members::{define_data, define_value};
use crate::modules::js::{arg, functions, get, is_undefined, methods, node_state, Context};
use quench_runtime::{RootId, RootedError};
use std::cell::Cell;

#[path = "source_map_shared_vm/construct.rs"]
mod construct;
#[path = "source_map_shared_vm/decode.rs"]
mod decode;
#[path = "source_map_shared_vm/lookup.rs"]
mod lookup;
#[path = "source_map_shared_vm/source_data.rs"]
mod source_data;

pub(crate) use construct::{construct, line_lengths_getter, payload};
pub(crate) use lookup::find_entry;
use lookup::origin_at;
use source_data::{line_lengths, source_map_data, source_mapping_url};

/// Which source maps are honoured (`module.getSourceMapsSupport()`).
#[derive(Clone, Copy)]
pub(crate) struct Support {
    pub(crate) enabled: bool,
    pub(crate) node_modules: bool,
    pub(crate) generated_code: bool,
}

thread_local! {
    /// The support switches, read from `--enable-source-maps` on first use.
    static SUPPORT: Cell<Option<Support>> = const { Cell::new(None) };
}

/// The memoized `getSourceMapsSupport()` object, replaced when the switches change.
/// The `support` options `enableSourceMaps` reads, in the order their values are stored.
const SUPPORT_SWITCHES: [&str; 2] = ["nodeModules", "generatedCode"];
const SUPPORT_OBJECT: &str = "\0native:source-maps-support";
/// The cache of loaded modules' source maps, by module URL.
const MODULE_CACHE: &str = "\0native:source-map-cache";
const MAPPINGS_SLOT: &str = "\0SourceMap.mappings";
const PAYLOAD_SLOT: &str = "\0SourceMap.payload";
const LINE_LENGTHS_SLOT: &str = "\0SourceMap.lineLengths";

pub(crate) fn support(c: &mut Context<'_>) -> Support {
    if let Some(support) = SUPPORT.get() {
        return support;
    }
    let enabled = node_state(c)
        .borrow()
        .config
        .cli
        .enabled("--enable-source-maps");
    let support = Support {
        enabled,
        node_modules: enabled,
        generated_code: enabled,
    };
    SUPPORT.set(Some(support));
    support
}

pub(crate) fn set_support(c: &mut Context<'_>, support: Support) {
    SUPPORT.set(Some(support));
    if let Some(cell) = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(SUPPORT_OBJECT)
        .copied()
    {
        let undefined = c.undefined();
        let _ = c.set_named_property_rooted(cell, "0", undefined);
    }
}

/// `module.getSourceMapsSupport()`: a frozen `{ enabled, nodeModules, generatedCode }`.
pub(crate) fn get_support(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let cell = crate::modules::js::memo(c, SUPPORT_OBJECT, |c| c.array_rooted(&[]))?;
    let memoized = get(c, cell, "0")?;
    if !is_undefined(c, memoized) {
        return Ok(memoized);
    }
    let support = support(c);
    let object = c.null_object_rooted()?;
    for (name, value) in [
        ("enabled", support.enabled),
        ("nodeModules", support.node_modules),
        ("generatedCode", support.generated_code),
    ] {
        let value = c.boolean(value);
        define_value(c, object, name, value, Attrs::ENUMERABLE)?;
    }
    c.prevent_extensions_rooted(object)?;
    let read_only = ["enabled", "nodeModules", "generatedCode"].map(|name| Member::Descriptor {
        key: Key::Name(name),
        fields: DescriptorSlots::attributes(AttrUpdate::only(
            Attrs::of(&[Attr::Writable, Attr::Configurable]),
            Attrs::of(&[]),
        )),
    });
    install_members(c, object, &read_only, Attrs::ENUMERABLE, &[])?;
    define_data(c, cell, &[(Key::Name("0"), object)], Attrs::ENUMERABLE)?;
    Ok(object)
}

/// `module.setSourceMapsSupport(enabled[, { nodeModules, generatedCode }])`.
pub(crate) fn set_support_operation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let enabled = arg(c, args, 0);
    let enabled = validate_boolean(c, enabled, "enabled")?;
    let options = arg(c, args, 1);
    let mut switches = [false; SUPPORT_SWITCHES.len()];
    if !is_undefined(c, options) {
        validate_object(c, options, "options")?;
        for (switch, name) in switches.iter_mut().zip(SUPPORT_SWITCHES) {
            let value = get(c, options, name)?;
            if !is_undefined(c, value) {
                *switch = validate_boolean(c, value, &format!("options.{name}"))?;
            }
        }
    }
    set_support(
        c,
        Support {
            enabled,
            node_modules: switches[0],
            generated_code: switches[1],
        },
    );
    Ok(c.undefined())
}

/// The support functions `node:module` and `internal/source_map/source_map_cache` export.
const SUPPORT_FUNCTIONS: [(&str, MarkedOperation); 3] = [
    ("findSourceMap", marked_operation!("sourceMapFind")),
    (
        "getSourceMapsSupport",
        marked_operation!("sourceMapsSupportGet"),
    ),
    (
        "setSourceMapsSupport",
        marked_operation!("sourceMapsSupportSet"),
    ),
];

/// Defines `findSourceMap`, `getSourceMapsSupport`, `setSourceMapsSupport` and, for
/// `node:module`, `SourceMap` on `target`.
pub(crate) fn install(
    c: &mut Context<'_>,
    target: RootId,
    with_class: bool,
) -> Result<(), RootedError> {
    functions(c, target, &SUPPORT_FUNCTIONS)?;
    if with_class {
        // The class is built on its first read: `module` holds it, and nearly no run reads it, while building it
        // was about 207K instructions of every start-up's 11.6M (hello.js, x86_64, 2026-11-26).
        let data = c.record_rooted(false, &["target"], &[target])?;
        let initializer = c.host_function_named_with_data(
            marked_operation!("sourceMapClassExport").id(),
            "",
            data,
        )?;
        c.define_lazy_data_properties_rooted(target, &["SourceMap"], true, initializer)?;
    }
    Ok(())
}

/// The lazy `SourceMap` export's initializer (`install`): builds the class and puts it on its holder.
pub(crate) fn class_export(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let target = get(c, data, "target")?;
    let class = source_map_class(c)?;
    define_data(
        c,
        target,
        &[(Key::Name("SourceMap"), class)],
        Attrs::ENUMERABLE,
    )?;
    Ok(c.undefined())
}

/// `internal/source_map/source_map_cache`.
pub(crate) fn cache_module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    install(c, module, false)?;
    Ok(module)
}

fn under_node_modules(url: &str) -> bool {
    url.contains("/node_modules/")
}

/// Node's `maybeCacheSourceMap` for a CommonJS module compiled from `source`: with source
/// maps enabled, records the map its magic comment names under the module's URL.
pub(crate) fn maybe_cache(
    c: &mut Context<'_>,
    filename: &std::path::Path,
    source: &str,
) -> Result<(), RootedError> {
    let support = support(c);
    if !support.enabled {
        return Ok(());
    }
    let Ok(module_url) = url::Url::from_file_path(filename) else {
        return Ok(());
    };
    if !support.node_modules && under_node_modules(module_url.as_str()) {
        return Ok(());
    }
    let Some(map_url) = source_mapping_url(source) else {
        return Ok(());
    };
    let entry = cache_entry(c, &module_url, source, map_url)?;
    let cache = crate::modules::js::memo(c, MODULE_CACHE, |c| c.null_object_rooted())?;
    let install_key = c.string_rooted(module_url.as_str());
    define_data(
        c,
        cache,
        &[(Key::Rooted(install_key), entry)],
        Attrs::ENUMERABLE,
    )
}

/// A module's cache entry: its `lineLengths`, and the `data` of the source map `map_url` names.
fn cache_entry(
    c: &mut Context<'_>,
    module_url: &url::Url,
    source: &str,
    map_url: &str,
) -> Result<RootId, RootedError> {
    let entry = c.null_object_rooted()?;
    let lengths = line_lengths(source)
        .into_iter()
        .map(|length| c.number(length))
        .collect::<Vec<_>>();
    let lengths = c.array_rooted(&lengths)?;
    define_data(
        c,
        entry,
        &[(Key::Name("lineLengths"), lengths)],
        Attrs::ENUMERABLE,
    )?;
    let data = match source_map_data(module_url, map_url) {
        Some(json) => c.parse_json_rooted(&json)?,
        None => c.null(),
    };
    define_data(c, entry, &[(Key::Name("data"), data)], Attrs::ENUMERABLE)?;
    Ok(entry)
}

/// `module.findSourceMap(path)`: the `SourceMap` of the loaded module at `path` (a path or
/// URL), made on first request.
pub(crate) fn find_source_map(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let path = arg(c, args, 0);
    let Some(path) = c.string_text(path)? else {
        return Ok(undefined);
    };
    if path.starts_with("node:") || (!support(c).node_modules && under_node_modules(&path)) {
        return Ok(undefined);
    }
    let Some(url) = module_url_text(&path) else {
        return Ok(undefined);
    };
    let cache = crate::modules::js::memo(c, MODULE_CACHE, |c| c.null_object_rooted())?;
    let entry = get(c, cache, &url)?;
    if is_undefined(c, entry) {
        return Ok(undefined);
    }
    let data = get(c, entry, "data")?;
    if c.rooted_value(data).is_some_and(|value| value.is_null()) {
        return Ok(undefined);
    }
    entry_source_map(c, entry, data)
}

/// The URL text a `findSourceMap` path names: an absolute URL, or the file URL of a path.
fn module_url_text(path: &str) -> Option<String> {
    match url::Url::parse(path) {
        Ok(url) if url.scheme().len() > 1 => Some(url.to_string()),
        _ => url::Url::from_file_path(path)
            .ok()
            .map(|url| url.to_string()),
    }
}

/// The `SourceMap` an entry's data makes, memoized on the entry as `sourceMap`.
fn entry_source_map(
    c: &mut Context<'_>,
    entry: RootId,
    data: RootId,
) -> Result<RootId, RootedError> {
    let made = get(c, entry, "sourceMap")?;
    if !is_undefined(c, made) {
        return Ok(made);
    }
    let options = c.null_object_rooted()?;
    let lengths = get(c, entry, "lineLengths")?;
    define_data(
        c,
        options,
        &[(Key::Name("lineLengths"), lengths)],
        Attrs::ENUMERABLE,
    )?;
    let constructor = source_map_class(c)?;
    let made = c.construct_rooted(constructor, constructor, &[data, options])?;
    define_data(
        c,
        entry,
        &[(Key::Name("sourceMap"), made)],
        Attrs::ENUMERABLE,
    )?;
    Ok(made)
}

/// `findOrigin(lineNumber, columnNumber)`, one-based: the original position, offset from
/// the entry's as the request is from the entry's generated position.
pub(crate) fn find_origin(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let line = arg(c, args, 0);
    let line = c.to_number(line)?;
    let column = arg(c, args, 1);
    let column = c.to_number(column)?;
    let result = c.object_rooted()?;
    let Some(origin) = origin_at(c, this, line - 1.0, column - 1.0)? else {
        return Ok(result);
    };
    write_origin(c, result, &origin, line, column)?;
    Ok(result)
}

/// Writes the origin `findOrigin` reports onto `result`: the name, the file, and the original
/// position the request's generated position is offset from.
fn write_origin(
    c: &mut Context<'_>,
    result: RootId,
    origin: &lookup::Origin,
    line: f64,
    column: f64,
) -> Result<(), RootedError> {
    define_data(
        c,
        result,
        &[(Key::Name("name"), origin.name)],
        Attrs::ENUMERABLE,
    )?;
    define_data(
        c,
        result,
        &[(Key::Name("fileName"), origin.source)],
        Attrs::ENUMERABLE,
    )?;
    let line = c.number(origin.original[0] + (line - origin.generated[0]));
    define_data(
        c,
        result,
        &[(Key::Name("lineNumber"), line)],
        Attrs::ENUMERABLE,
    )?;
    let column = c.number(origin.original[1] + (column - origin.generated[1]));
    define_data(
        c,
        result,
        &[(Key::Name("columnNumber"), column)],
        Attrs::ENUMERABLE,
    )?;
    Ok(())
}

/// `module.SourceMap`.
pub(crate) fn source_map_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::js::memo(c, "\0native:SourceMap", |c| {
        let class = c.host_constructor_named(operation!("sourceMapConstruct"), "SourceMap")?;
        let prototype = get(c, class, "prototype")?;
        for (name, operation) in [
            ("payload", marked_operation!("sourceMapPayload")),
            ("lineLengths", marked_operation!("sourceMapLineLengths")),
        ] {
            let key = c.string_rooted(name);
            install_members(
                c,
                prototype,
                &[Member::Accessor(Accessor {
                    key: Key::Rooted(key),
                    getter: operation,
                    setter: None,
                    getter_data: MethodData::Plain,
                    setter_data: MethodData::Plain,
                    naming: AccessorName::Keyed,
                })],
                Attrs::CONFIGURABLE,
                &[],
            )?;
        }
        methods(
            c,
            prototype,
            &[
                ("findEntry", marked_operation!("sourceMapFindEntry")),
                ("findOrigin", marked_operation!("sourceMapFindOrigin")),
            ],
        )?;
        Ok(class)
    })
}

/// Node's `cloneSourceMapV3`: a copy whose array members are copied too.
fn clone_payload(c: &mut Context<'_>, payload: RootId) -> Result<RootId, RootedError> {
    validate_object(c, payload, "payload")?;
    let clone = c.object_rooted()?;
    for key in c.enumerable_own_keys_rooted(payload, true, true)? {
        let mut value = c.get_property_rooted(payload, key)?;
        if c.is_array_rooted(value)? {
            let values = c.array_like_values_rooted(value)?;
            value = c.array_rooted(&values)?;
        }
        define_data(c, clone, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)?;
    }
    Ok(clone)
}

fn slot(c: &mut Context<'_>, this: RootId, name: &str) -> Result<RootId, RootedError> {
    match super::private_slots::read(c, this, MAPPINGS_SLOT)? {
        Some(_) => Ok(super::private_slots::read(c, this, name)?.unwrap_or_else(|| c.undefined())),
        None => {
            let error = c.type_error_rooted("Receiver must be an instance of class SourceMap")?;
            Err(c.throw(error))
        }
    }
}
