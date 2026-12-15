//! `node:url` (lib/url.js) and the `internal/url` namespace host code converts file URLs
//! through: the WHATWG classes (`url_whatwg_shared_vm`), the legacy API
//! (`url_legacy_shared_vm`) and the file URL conversions, in the child modules.
#[path = "url_shared_vm/file_path.rs"]
mod file_path;
#[path = "url_shared_vm/http_options.rs"]
mod http_options;
#[path = "url_shared_vm/path_url.rs"]
mod path_url;

pub(crate) use file_path::{file_url_to_path, file_url_to_path_buffer};
pub(crate) use http_options::url_to_http_options;
pub(crate) use path_url::path_to_file_url;

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, arg, get, node_state};
use quench_runtime::{RootId, RootedError, ValueType};

/// The `url` exports beyond the classes, in Node's order: (name, operation, length).
const LEGACY_EXPORTS: &[(&str, &str, MarkedOperation, f64)] = &[
    (
        "parse",
        "urlParse",
        marked_operation!("urlLegacyParse"),
        3.0,
    ),
    (
        "resolve",
        "urlResolve",
        marked_operation!("urlLegacyResolve"),
        2.0,
    ),
    (
        "resolveObject",
        "urlResolveObject",
        marked_operation!("urlLegacyResolveObject"),
        2.0,
    ),
    (
        "format",
        "urlFormat",
        marked_operation!("urlLegacyFormat"),
        2.0,
    ),
];
const CONVERSIONS: &[(&str, MarkedOperation, f64)] = &[
    ("domainToASCII", marked_operation!("urlDomainToASCII"), 1.0),
    (
        "domainToUnicode",
        marked_operation!("urlDomainToUnicode"),
        1.0,
    ),
    ("pathToFileURL", marked_operation!("urlPathToFileURL"), 2.0),
    ("fileURLToPath", marked_operation!("fileURLToPath"), 1.0),
    (
        "fileURLToPathBuffer",
        marked_operation!("fileURLToPathBuffer"),
        1.0,
    ),
    (
        "urlToHttpOptions",
        marked_operation!("urlToHttpOptions"),
        1.0,
    ),
];
/// `internal/url` helpers beyond the public conversions.
const INTERNALS: &[(&str, MarkedOperation, f64)] = &[
    ("isURL", marked_operation!("urlIsURL"), 1.0),
    ("toPathIfFileURL", marked_operation!("toPathIfFileURL"), 1.0),
];

fn export(
    c: &mut Context<'_>,
    object: RootId,
    export: &str,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    length: f64,
) -> Result<(), RootedError> {
    let function = c.host_function_named(operation, name)?;
    let key = c.string_rooted("length");
    let length = c.number(length);
    install_members(
        c,
        function,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[length],
    )?;
    let install_key = c.string_rooted(export);
    install_members(
        c,
        object,
        &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[function],
    )
}

use crate::modules::util_shared_vm::type_of_value as type_of;

/// `node:url`.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    let url = super::url_legacy_shared_vm::class(c)?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("Url"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[url],
    )?;
    for &(name, function_name, operation, length) in LEGACY_EXPORTS {
        export(c, module, name, function_name, operation.id(), length)?;
    }
    let (url, params) = super::url_whatwg_shared_vm::classes(c)?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("URL"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[url],
    )?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("URLSearchParams"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[params],
    )?;
    for &(name, operation, length) in CONVERSIONS {
        export(c, module, name, name, operation.id(), length)?;
    }
    Ok(module)
}

/// The `internal/url` namespace: the classes, the conversions and `isURL`.
pub(crate) fn internal_module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    let (url, params) = super::url_whatwg_shared_vm::classes(c)?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("URL"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[url],
    )?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("URLSearchParams"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[params],
    )?;
    for &(name, operation, length) in CONVERSIONS.iter().chain(INTERNALS) {
        export(c, module, name, name, operation.id(), length)?;
    }
    Ok(module)
}

/// `isURL`: Node's URL-like shape test (`href` and `protocol`, no `auth` or `path`).
pub(crate) fn is_url_like(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(value)? {
        if c.string_text(value)?.is_some() && !strings_have_href(c)? {
            return Ok(false);
        }
        if type_of(c, value).is_nullish() {
            return Ok(false);
        }
    }
    let href = get(c, value, "href")?;
    if !c.truthy_rooted(href)? {
        return Ok(false);
    }
    let protocol = get(c, value, "protocol")?;
    if !c.truthy_rooted(protocol)? {
        return Ok(false);
    }
    let auth = get(c, value, "auth")?;
    let path = get(c, value, "path")?;
    Ok(type_of(c, auth) == ValueType::Undefined && type_of(c, path) == ValueType::Undefined)
}

pub(crate) fn is_url_operation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let result = is_url_like(c, value)?;
    Ok(c.boolean(result))
}

/// Whether a string primitive finds an `href` property (its prototype chain is the realm's
/// `String.prototype` and `Object.prototype`); [[HasProperty]] on them runs no script.
fn strings_have_href(c: &mut Context<'_>) -> Result<bool, RootedError> {
    // The intrinsic `String.prototype`, read once: every path argument asks.
    const CACHE_KEY: &str = "\0url:String.prototype";
    let shared = node_state(c);
    let cached = shared.borrow().apis.builtin_cache.get(CACHE_KEY).copied();
    let prototype = match cached {
        Some(prototype) => prototype,
        None => {
            let prototype = c.with_startup_intrinsics(|c| {
                let global = c.global_root()?;
                let constructor = get(c, global, "String")?;
                get(c, constructor, "prototype")
            })?;
            let retained = c.retain(prototype)?;
            shared
                .borrow_mut()
                .apis
                .builtin_cache
                .insert(CACHE_KEY.to_owned(), retained);
            retained
        }
    };
    let key = c.string_rooted("href");
    c.has_property_rooted(prototype, key)
}

pub(crate) fn to_path_if_file_url(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    if !is_url_like(c, value)? {
        return Ok(value);
    }
    file_url_to_path(c, this, &[value])
}

/// `options.windows`, or the host platform's convention.
fn windows_option(c: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    if c.is_object_rooted(options)? {
        let windows = get(c, options, "windows")?;
        if !type_of(c, windows).is_nullish() {
            return c.truthy_rooted(windows);
        }
    }
    Ok(cfg!(windows))
}

/// Parses `text` as a WHATWG URL, or throws for it.
fn parse_url_text(c: &mut Context<'_>, text: &str) -> Result<url::Url, RootedError> {
    match url::Url::parse(text) {
        Ok(url) => Ok(url),
        Err(_) => Err(super::url_whatwg_shared_vm::invalid_url(c, text, None)?),
    }
}

/// The realm's `decodeURIComponent` of `text` (shared with `url_legacy_shared_vm`).
pub(super) fn decode_uri_component(c: &mut Context<'_>, text: &str) -> Result<String, RootedError> {
    let global = c.global_root()?;
    let decode = get(c, global, "decodeURIComponent")?;
    let text = c.string_rooted(text);
    let undefined = c.undefined();
    let decoded = c.call_rooted(decode, undefined, &[text])?;
    c.to_string(decoded)
}

/// `url.domainToASCII(domain)` and `url.domainToUnicode(domain)`.
fn domain(c: &mut Context<'_>, args: &[RootId], name: &str) -> Result<RootId, RootedError> {
    if args.is_empty() {
        let error = c.type_error_rooted("The \"domain\" argument must be specified")?;
        super::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::MISSING_ARGS,
        )?;
        return Err(c.throw(error));
    }
    let text = c.to_string(args[0])?;
    let text = c.string_rooted(&text);
    let binding = super::url_binding_shared_vm::binding(c)?;
    let convert = get(c, binding, name)?;
    let undefined = c.undefined();
    c.call_rooted(convert, undefined, &[text])
}

pub(crate) fn domain_to_ascii(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    domain(c, args, "domainToASCII")
}

pub(crate) fn domain_to_unicode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    domain(c, args, "domainToUnicode")
}

/// `url.format(URL, options)`: the serialization with Node's fragment, unicode, search and
/// auth switches.
pub(crate) fn format_whatwg(
    c: &mut Context<'_>,
    href: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let mut flags = [true, false, true, true];
    if !type_of(c, options).is_nullish() {
        if type_of(c, options) != ValueType::Object {
            return Err(super::util_shared_vm::argument_type_error(
                c, options, "options", "Object",
            )?);
        }
        for (flag, name) in flags
            .iter_mut()
            .zip(["fragment", "unicode", "search", "auth"])
        {
            let value = get(c, options, name)?;
            if !type_of(c, value).is_nullish() {
                *flag = c.truthy_rooted(value)?;
            }
        }
    }
    let binding = super::url_binding_shared_vm::binding(c)?;
    let format = get(c, binding, "format")?;
    let mut arguments = vec![href];
    for flag in flags {
        arguments.push(c.boolean(flag));
    }
    let undefined = c.undefined();
    c.call_rooted(format, undefined, &arguments)
}

/// A string argument, or the serialization of a URL object; `None` for anything else.
pub(crate) fn url_argument_text(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<String>, RootedError> {
    if let Some(text) = c.string_text(value)? {
        return Ok(Some(text));
    }
    if !is_url_like(c, value)? {
        return Ok(None);
    }
    let href = get(c, value, "href")?;
    c.string_text(href)
}
