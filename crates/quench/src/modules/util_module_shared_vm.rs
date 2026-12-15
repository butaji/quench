//! `node:util` in Rust (lib/util.js): the module's exports over the native inspector
//! (`util_inspect_shared_vm`), predicates, comparisons and policies.
use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attr, Attrs, Key};
use crate::modules::js::{arg, functions, get, node_state, Context};
use crate::modules::util_inspect_shared_vm::{self as inspect, DefaultOption};
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{BuiltinBrand, RootId, RootedError, ValueType};

#[path = "util_module_shared_vm/abort.rs"]
mod abort;
#[path = "util_module_shared_vm/call_sites.rs"]
mod call_sites;
#[path = "util_module_shared_vm/deprecation.rs"]
mod deprecation;
#[path = "util_module_shared_vm/predicates.rs"]
mod predicates;
#[path = "util_module_shared_vm/primordials.rs"]
mod primordials;
#[path = "util_module_shared_vm/promisify.rs"]
mod promisify;
#[path = "util_module_shared_vm/system_errors.rs"]
mod system_errors;
#[path = "util_module_shared_vm/types.rs"]
mod types;

pub(crate) use abort::{
    aborted, aborted_resolve, transferable_abort_controller, transferable_abort_signal,
};
pub(crate) use call_sites::{get_call_site, get_call_sites};
pub(crate) use deprecation::{
    deprecate, deprecated, deprecated_export, deprecated_wrapper, emit_deprecation,
};
pub(crate) use predicates::legacy_is;
pub(crate) use primordials::{
    build_primordials, color_alias_get, color_alias_set, inspect_defaults_get, inspect_defaults_set,
};
pub(crate) use promisify::{
    close_promise, disposed_promise, promisified, promisify, promisify_settle,
};
pub(crate) use system_errors::{
    errno_exception, exception_with_host_port, get_system_error_map, get_system_error_message,
    get_system_error_name,
};
pub(crate) use types::{is_key_class, key_type_check, types_check, types_object, TYPES};

use deprecation::{EXTEND_DEPRECATION, LOG_DEPRECATION};
use predicates::export_predicates;
use primordials::decorate_inspect;

/// The registry key of `util.promisify.custom`.
pub(crate) const PROMISIFY_CUSTOM: &str = "nodejs.util.promisify.custom";

pub(super) fn type_of(c: &Context<'_>, value: RootId) -> ValueType {
    c.value_type_rooted(value).unwrap_or(ValueType::Undefined)
}

fn function(
    c: &mut Context<'_>,
    operation_name: quench_runtime::HostFunctionId,
    name: &str,
) -> Result<RootId, RootedError> {
    c.host_function_named(operation_name, name)
}

fn function_with(
    c: &mut Context<'_>,
    operation_name: quench_runtime::HostFunctionId,
    name: &str,
    data: RootId,
) -> Result<RootId, RootedError> {
    c.host_function_named_with_data(operation_name, name, data)
}

pub(super) fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

use crate::modules::util_shared_vm::require_string as validate_string;

/// The exports of `node:util`, in Node's order, and the formatter identities it shares.
pub(crate) fn build(
    c: &mut Context<'_>,
    primordials: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let module = c.object_rooted()?;
    let inspect_function = decorate_inspect(c, primordials)?;
    export_support(c, module)?;
    export_formatting(c, module, inspect_function)?;
    export_introspection(c, module)?;
    define_data(c, module, &[(Key::Name("inspect"), inspect_function)], Attrs::ENUMERABLE)?;
    export_predicates(c, module)?;
    export_log_and_promisify(c, module, primordials)?;
    export_text_and_abort(c, module)?;
    export_late(c, module)?;
    let formatters = formatter_identities(c, module)?;
    Ok((module, formatters))
}

/// The error helpers, `_extend`, `callbackify` and `debuglog`.
fn export_support(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    export_functions(
        c,
        module,
        &[
            (
                "_errnoException",
                crate::host::shared_vm::operation!("utilErrnoException"),
            ),
            (
                "_exceptionWithHostPort",
                crate::host::shared_vm::operation!("utilExceptionWithHostPort"),
            ),
        ],
    )?;
    let extend = function(
        c,
        crate::host::shared_vm::operation!("utilExtend"),
        "_extend",
    )?;
    let extend = deprecated_export(c, extend, EXTEND_DEPRECATION)?;
    define_data(c, module, &[(Key::Name("_extend"), extend)], Attrs::ENUMERABLE)?;
    let callbackify = super::util_callbackify_shared_vm::function(c)?;
    define_data(c, module, &[(Key::Name("callbackify"), callbackify)], Attrs::ENUMERABLE)?;
    let debuglog = function(
        c,
        crate::host::shared_vm::operation!("utilDebuglog"),
        "debuglog",
    )?;
    define_data(c, module, &[(Key::Name("debug"), debuglog)], Attrs::ENUMERABLE)?;
    define_data(c, module, &[(Key::Name("debuglog"), debuglog)], Attrs::ENUMERABLE)
}

/// `deprecate`, `format`, `styleText` and `formatWithOptions`.
fn export_formatting(
    c: &mut Context<'_>,
    module: RootId,
    inspect_function: RootId,
) -> Result<(), RootedError> {
    export_functions(
        c,
        module,
        &[
            (
                "deprecate",
                crate::host::shared_vm::operation!("utilDeprecate"),
            ),
            ("format", crate::host::shared_vm::operation!("utilFormat")),
        ],
    )?;
    let style = super::util_style_shared_vm::function(c, inspect_function)?;
    define_data(c, module, &[(Key::Name("styleText"), style)], Attrs::ENUMERABLE)?;
    export_functions(
        c,
        module,
        &[(
            "formatWithOptions",
            crate::host::shared_vm::operation!("utilFormatWithOptions"),
        )],
    )
}

/// `getCallSite`, the call-site and system-error helpers and `inherits`.
fn export_introspection(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let get_call_site = function(
        c,
        crate::host::shared_vm::operation!("utilGetCallSite"),
        "deprecated",
    )?;
    define_data(c, module, &[(Key::Name("getCallSite"), get_call_site)], Attrs::ENUMERABLE)?;
    export_functions(
        c,
        module,
        &[
            (
                "getCallSites",
                crate::host::shared_vm::operation!("utilGetCallSitesPublic"),
            ),
            (
                "getSystemErrorMap",
                crate::host::shared_vm::operation!("utilGetSystemErrorMap"),
            ),
            (
                "getSystemErrorName",
                crate::host::shared_vm::operation!("utilGetSystemErrorName"),
            ),
            (
                "getSystemErrorMessage",
                crate::host::shared_vm::operation!("utilGetSystemErrorMessage"),
            ),
            (
                "inherits",
                crate::host::shared_vm::operation!("utilInherits"),
            ),
        ],
    )
}

/// `log` and `promisify`, with `promisify.custom` shared with the primordials.
fn export_log_and_promisify(
    c: &mut Context<'_>,
    module: RootId,
    primordials: RootId,
) -> Result<(), RootedError> {
    let log = function(c, crate::host::shared_vm::operation!("utilLog"), "log")?;
    let log = deprecated_export(c, log, LOG_DEPRECATION)?;
    define_data(c, module, &[(Key::Name("log"), log)], Attrs::ENUMERABLE)?;
    let promisify = function(
        c,
        crate::host::shared_vm::operation!("utilPromisify"),
        "promisify",
    )?;
    let custom = get(c, primordials, "promisifyCustom")?;
    define_data(c, promisify, &[(Key::Name("custom"), custom)], Attrs::ENUMERABLE)?;
    define_data(c, module, &[(Key::Name("promisify"), promisify)], Attrs::ENUMERABLE)
}

/// `stripVTControlCharacters`, `toUSVString`, the transferable abort objects and `aborted`.
fn export_text_and_abort(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    export_functions(
        c,
        module,
        &[
            (
                "stripVTControlCharacters",
                crate::host::shared_vm::operation!("utilStripVTControlCharacters"),
            ),
            (
                "toUSVString",
                crate::host::shared_vm::operation!("utilToUSVString"),
            ),
            (
                "transferableAbortSignal",
                crate::host::shared_vm::operation!("utilTransferableAbortSignal"),
            ),
            (
                "transferableAbortController",
                crate::host::shared_vm::operation!("utilTransferableAbortController"),
            ),
            ("aborted", crate::host::shared_vm::operation!("utilAborted")),
        ],
    )
}

/// The `format` and `formatWithOptions` identities the inspector shares, once the module is
/// complete.
fn formatter_identities(c: &mut Context<'_>, module: RootId) -> Result<RootId, RootedError> {
    let formatters = c.null_object_rooted()?;
    for name in ["format", "formatWithOptions"] {
        let value = get(c, module, name)?;
        let key = c.string_rooted(name);
        define_data(
            c,
            formatters,
            &[(Key::Rooted(key), value)],
            Attrs::of(&[Attr::Enumerable]),
        )?;
    }
    super::console_shared_vm::note_inspect_loaded(c)?;
    Ok(formatters)
}

fn export_functions(
    c: &mut Context<'_>,
    module: RootId,
    exports: &[(&str, quench_runtime::HostFunctionId)],
) -> Result<(), RootedError> {
    functions(c, module, exports)
}

/// The exports after `aborted`: `types`, the parsers, the lazy text codecs, MIME classes,
/// `diff` and `setTraceSigInt`.
fn export_late(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let types = types_object(c)?;
    define_data(c, module, &[(Key::Name("types"), types)], Attrs::ENUMERABLE)?;
    export_functions(
        c,
        module,
        &[("parseEnv", crate::host::shared_vm::operation!("parseEnv"))],
    )?;
    let parse_args = super::util_parse_args_shared_vm::function(c)?;
    define_data(c, module, &[(Key::Name("parseArgs"), parse_args)], Attrs::ENUMERABLE)?;
    for name in ["TextDecoder", "TextEncoder"] {
        let name_value = c.string_rooted(name);
        let data = c.record_rooted(false, &["module", "name"], &[module, name_value])?;
        let initializer = function_with(
            c,
            crate::host::shared_vm::operation!("utilGlobalExport"),
            "",
            data,
        )?;
        c.define_lazy_data_properties_rooted(module, &[name], true, initializer)?;
    }
    let (mime, params) = super::util_mime_shared_vm::classes(c)?;
    define_data(c, module, &[(Key::Name("MIMEType"), mime)], Attrs::ENUMERABLE)?;
    define_data(c, module, &[(Key::Name("MIMEParams"), params)], Attrs::ENUMERABLE)?;
    export_functions(
        c,
        module,
        &[
            ("diff", crate::host::shared_vm::operation!("utilDiff")),
            (
                "setTraceSigInt",
                crate::host::shared_vm::operation!("utilSetTraceSigInt"),
            ),
        ],
    )
}

/// `sys` (lib/sys.js): the util module, with DEP0025 when first required.
pub(crate) fn sys_module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = super::util_shared_vm::module(c)?;
    let process = process(c)?;
    let emit = get(c, process, "emitWarning")?;
    let message = c.string_rooted("sys is deprecated. Use util instead.");
    let kind = c.string_rooted("DeprecationWarning");
    let code = c.string_rooted("DEP0025");
    c.call_rooted(emit, process, &[message, kind, code])?;
    Ok(module)
}

/// `util.inherits(ctor, superCtor)`.
pub(crate) fn inherits(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let constructor = arg(c, args, 0);
    let parent = arg(c, args, 1);
    for (value, name) in [(constructor, "ctor"), (parent, "superCtor")] {
        if type_of(c, value).is_nullish() {
            return Err(super::util_shared_vm::argument_type_error(
                c, value, name, "function",
            )?);
        }
    }
    let parent_prototype = get(c, parent, "prototype")?;
    if type_of(c, parent_prototype) == ValueType::Undefined {
        return Err(super::util_shared_vm::argument_type_error(
            c,
            parent_prototype,
            "superCtor.prototype",
            "object",
        )?);
    }
    let key = c.string_rooted("super_");
    define_data(c, constructor, &[(Key::Rooted(key), parent)], Attrs::HIDDEN)?;
    let prototype = get(c, constructor, "prototype")?;
    c.set_prototype_rooted(prototype, parent_prototype)?;
    Ok(c.undefined())
}

/// `util._extend(target, source)`.
pub(crate) fn extend(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = arg(c, args, 0);
    let source = arg(c, args, 1);
    if !c.is_object_rooted(source)? || !c.truthy_rooted(source)? {
        return Ok(target);
    }
    for key in c.enumerable_own_keys_rooted(source, false, true)? {
        let value = c.get_property_rooted(source, key)?;
        c.set_property_rooted(target, key, value, target)?;
    }
    Ok(target)
}

/// `util.stripVTControlCharacters(str)`.
pub(crate) fn strip_vt_control_characters(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    validate_string(c, value, "str")?;
    let units = c.string_code_units(value)?.unwrap_or_default();
    Ok(c.string_units_rooted(&super::util_strip::strip_vt_control_units(&units)))
}

/// `util.toUSVString(string)`: lone surrogates become U+FFFD.
pub(crate) fn to_usv_string(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let units = c.to_string_code_units(value)?;
    let text = String::from_utf16_lossy(&units);
    Ok(c.string_rooted(&text))
}

/// `setTraceSigInt(enable)`: the SIGINT trace hook has no native backend; the switch is
/// validated as Node validates it.
pub(crate) fn set_trace_sig_int(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let enable = arg(c, args, 0);
    if type_of(c, enable) != ValueType::Boolean {
        return Err(super::util_shared_vm::argument_type_error(
            c, enable, "enable", "boolean",
        )?);
    }
    Ok(c.undefined())
}

/// Each codec export initializes independently. TextEncoder shares its original constructor
/// with the global even after a script replaces that public binding.
pub(crate) fn global_export(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let module = get(c, data, "module")?;
    let name = get(c, data, "name")?;
    let name = c.to_string(name)?;
    let value = if name == "TextEncoder" {
        super::text_encoder_shared_vm::constructor(c)?
    } else {
        let global = c.global_root()?;
        get(c, global, &name)?
    };
    let install_key = c.string_rooted(&name);
    define_data(c, module, &[(Key::Rooted(install_key), value)], Attrs::ENUMERABLE)?;
    Ok(c.undefined())
}

/// `util.log(...args)`: `console.log('%s - %s', timestamp(), format(...args))`.
pub(crate) fn log(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    const MONTHS: [&str; 12] = quench_runtime::units::MONTH_ABBREVIATIONS;
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut local = unsafe { std::mem::zeroed::<libc::tm>() };
    unsafe { libc::localtime_r(&now, &mut local) };
    let stamp = format!(
        "{} {} {:02}:{:02}:{:02}",
        local.tm_mday, MONTHS[local.tm_mon as usize], local.tm_hour, local.tm_min, local.tm_sec
    );
    let message = inspect::format_with_options(c, None, args)?;
    let mut line = format!("{stamp} - ").encode_utf16().collect::<Vec<_>>();
    line.extend(message);
    let line = c.string_units_rooted(&line);
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("consoleGlobalInitialize");
    let console = get(c, global, "console")?;
    let log = get(c, console, "log")?;
    c.call_rooted(log, console, &[line])?;
    Ok(c.undefined())
}
