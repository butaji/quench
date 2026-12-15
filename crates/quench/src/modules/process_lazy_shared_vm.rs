//! `process`'s members Node defines late in bootstrap (lib/internal/bootstrap/node.js,
//! lib/internal/process/per_thread.js and lib/internal/process/finalization.js), defined
//! together on the first read of any of them (`process_surface::LAZY_MEMBERS`).
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{arg, functions, get, node_state, Context};
use quench_runtime::{DescriptorFields, RootId, RootedError};

#[path = "process_lazy_shared_vm/allowed_flags.rs"]
mod allowed_flags;
pub(crate) use allowed_flags::*;
#[path = "process_lazy_shared_vm/finalization.rs"]
mod finalization;
pub(crate) use finalization::*;

/// `process.debugPort` without an inspector: Node's default inspector port.
const DEFAULT_DEBUG_PORT: f64 = 9229.0;

/// The plain `process` methods: property and operation.
const METHODS: &[(&str, MarkedOperation)] = &[
    (
        "getActiveResourcesInfo",
        marked_operation!("processGetActiveResourcesInfo"),
    ),
    (
        "_getActiveRequests",
        marked_operation!("processGetActiveRequests"),
    ),
    ("availableMemory", marked_operation!("availableMemory")),
    ("constrainedMemory", marked_operation!("constrainedMemory")),
    (
        "setSourceMapsEnabled",
        marked_operation!("processSetSourceMapsEnabled"),
    ),
    ("abort", marked_operation!("processAbort")),
    (
        "getBuiltinModule",
        marked_operation!("processGetBuiltinModule"),
    ),
    ("ref", marked_operation!("processRef")),
    ("unref", marked_operation!("processUnref")),
];

const ALLOWED_FLAGS: &str = "allowedNodeEnvironmentFlags";

fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    key: RootId,
    get: RootId,
    set: Option<RootId>,
    enumerable: bool,
) -> Result<(), RootedError> {
    let fields = DescriptorFields {
        get: Some(get),
        set: Some(set.unwrap_or_else(|| c.undefined())),
        enumerable: Some(enumerable),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)
        .map(drop)
}

/// A startup intrinsic: `globalThis[constructor]`, or a member of its prototype.
fn intrinsic(
    c: &mut Context<'_>,
    constructor: &str,
    member: Option<&str>,
) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let constructor = get(c, global, constructor)?;
        match member {
            Some(member) => {
                let prototype = get(c, constructor, "prototype")?;
                get(c, prototype, member)
            }
            None => Ok(constructor),
        }
    })
}

/// Defines the lazy group.
pub(crate) fn initialize(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = process(c)?;
    functions(c, process, METHODS)?;
    #[cfg(unix)]
    super::process_metrics_shared_vm::define_methods(c, process)?;
    define_source_maps_enabled(c, process)?;
    let port = c.number(DEFAULT_DEBUG_PORT);
    install_members(
        c,
        process,
        &[Member::Data(Key::Name("debugPort"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[port],
    )?;
    define_allowed_flags(c, process)?;
    define_finalization(c, process)?;
    super::process_permission_shared_vm::define(c, process)?;
    Ok(c.undefined())
}

/// `sourceMapsEnabled`: a getter that reads the source-map support.
fn define_source_maps_enabled(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let key = c.string_rooted("sourceMapsEnabled");
    let getter = c.host_function_named(
        crate::host::shared_vm::operation!("processSourceMapsEnabled"),
        "get",
    )?;
    accessor(c, process, key, getter, None, true)
}

/// `allowedNodeEnvironmentFlags`: an accessor pair that becomes data once read.
fn define_allowed_flags(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let key = c.string_rooted(ALLOWED_FLAGS);
    let getter = c.host_function_named(
        crate::host::shared_vm::operation!("processAllowedFlagsGet"),
        "get",
    )?;
    let setter = c.host_function_named(
        crate::host::shared_vm::operation!("processAllowedFlagsSet"),
        "set",
    )?;
    accessor(c, process, key, getter, Some(setter), true)
}

/// `finalization`: an accessor pair over one cell, which holds the API once read.
fn define_finalization(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let cell = c.array_rooted(&[])?;
    let key = c.string_rooted("finalization");
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("processFinalizationGet"),
        "get",
        cell,
    )?;
    let setter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("processFinalizationSet"),
        "set",
        cell,
    )?;
    accessor(c, process, key, getter, Some(setter), true)
}

/// `process.getActiveResourcesInfo()`: the active requests (none are tracked), handles,
/// then timers.
pub(crate) fn active_resources_info(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let handles = super::process_shared_vm::get_active_network_resources(c, this, &[])?;
    let timers = super::timers_shared_vm::active_resources(c, this, &[])?;
    let mut resources = c.array_like_values_rooted(handles)?;
    resources.extend(c.array_like_values_rooted(timers)?);
    c.array_rooted(&resources)
}

/// `process._getActiveRequests()`.
pub(crate) fn active_requests(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    c.array_rooted(&[])
}

/// `process.sourceMapsEnabled`.
pub(crate) fn source_maps_enabled(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let enabled = super::source_map_shared_vm::support(c).enabled;
    Ok(c.boolean(enabled))
}

/// `process.setSourceMapsEnabled(enabled)`: the legacy switch, which also maps
/// `node_modules` and generated code.
pub(crate) fn set_source_maps_enabled(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let enabled = arg(c, args, 0);
    let Some(enabled) = c.rooted_value(enabled).and_then(|value| value.as_bool()) else {
        return Err(super::util_shared_vm::argument_type_error(
            c, enabled, "enabled", "boolean",
        )?);
    };
    super::source_map_shared_vm::set_support(
        c,
        super::source_map_shared_vm::Support {
            enabled,
            node_modules: enabled,
            generated_code: enabled,
        },
    );
    Ok(c.undefined())
}

/// `process.abort()`: ends the process with `SIGABRT` once what it wrote is out.
pub(crate) fn abort(_: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    std::process::abort()
}

/// `process.getBuiltinModule(id)`: the built-in `id` names, as Node's
/// `BuiltinModule.normalizeRequirableId` admits it, or `undefined`.
pub(crate) fn get_builtin_module(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    if c.string_text(id)?.is_none() {
        return Err(super::util_shared_vm::argument_type_error(
            c, id, "id", "string",
        )?);
    }
    let builtin = super::module_shared_vm::is_builtin(c, this, &[id])?;
    if !c.truthy_rooted(builtin)? {
        return Ok(c.undefined());
    }
    let global = c.global_root()?;
    let require = get(
        c,
        global,
        crate::host::shared_vm::commonjs::BOOTSTRAP_REQUIRE,
    )?;
    let undefined = c.undefined();
    c.call_rooted(require, undefined, &[id])
}

/// `process.ref(maybeRefable)` and `process.unref(maybeRefable)`: calls the value's
/// `Symbol.for(protocol)` method, or its `fallback` method.
fn call_ref_protocol(
    c: &mut Context<'_>,
    args: &[RootId],
    protocol: &str,
    fallback: &str,
) -> Result<RootId, RootedError> {
    let target = arg(c, args, 0);
    if c.is_object_rooted(target)? {
        let symbol_for = intrinsic(c, "Symbol", None)?;
        let symbol_for = get(c, symbol_for, "for")?;
        let description = c.string_rooted(protocol);
        let undefined = c.undefined();
        let symbol = c.call_rooted(symbol_for, undefined, &[description])?;
        let mut method = c.get_property_rooted(target, symbol)?;
        if !c.truthy_rooted(method)? {
            method = get(c, target, fallback)?;
        }
        if c.is_callable_rooted(method)? {
            c.call_rooted(method, target, &[])?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn ref_object(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    call_ref_protocol(c, args, "nodejs.ref", "ref")
}

pub(crate) fn unref_object(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    call_ref_protocol(c, args, "nodejs.unref", "unref")
}
