//! Shared-VM utilities and native builtin-brand predicates.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{get, node_state};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

// Node src/node_util.cc validates the native stack-frame request against this limit.
const NODE_CALL_SITE_FRAME_LIMIT: usize = 200;

pub(crate) use quench_runtime::units::MAX_SAFE_INTEGER;

/// The value's type tag, or `Undefined` when the root is no longer live.
pub(crate) fn type_of_value(c: &NativeContext<'_>, value: RootId) -> ValueType {
    c.value_type_rooted(value).unwrap_or(ValueType::Undefined)
}

/// The public module and original inspector share one canonical function identity.
#[derive(Clone, Copy)]
pub(crate) struct UtilIntrinsics {
    pub(crate) module: RootId,
    pub(crate) inspect: RootId,
    pub(crate) formatters: RootId,
    /// The originals and tables the formatter reads (`util_module_shared_vm::build_primordials`).
    pub(crate) primordials: RootId,
}

fn intrinsics(context: &mut NativeContext<'_>) -> Result<UtilIntrinsics, RootedError> {
    module(context)?;
    node_state(context)
        .borrow()
        .intrinsics
        .util
        .ok_or_else(|| RootedError::host("util intrinsics missing"))
}

pub(crate) fn internal_formatters(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    intrinsics(context).map(|api| api.formatters)
}

pub(crate) fn internal_inspect(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    intrinsics(context).map(|api| api.inspect)
}

pub(crate) fn primordials(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    intrinsics(context).map(|api| api.primordials)
}

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let cached = node_state(context).borrow().intrinsics.util;
    if let Some(api) = cached {
        return Ok(api.module);
    }
    let primordials = super::util_module_shared_vm::build_primordials(context)?;
    let primordials = context.retain(primordials)?;
    let inspect = get(context, primordials, "inspect")?;
    let inspect = context.retain(inspect)?;
    let (module, formatters) = super::util_module_shared_vm::build(context, primordials)?;
    let module = context.retain(module)?;
    let formatters = context.retain(formatters)?;
    node_state(context).borrow_mut().intrinsics.util = Some(UtilIntrinsics {
        module,
        inspect,
        formatters,
        primordials,
    });
    Ok(module)
}

pub(crate) fn parse_env(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let Some(text) = context.string_text(value)? else {
        return Err(argument_type_error(context, value, "content", "string")?);
    };
    let result = context.null_object_rooted()?;
    for (name, value) in crate::modules::util_env::parse_env_file(&text) {
        let key = context.string_rooted(&name);
        let value = context.string_rooted(&value);
        install_members(
            context,
            result,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(result)
}

/// Node inspect string literals: pick a delimiter, escape controls and lone
/// surrogates, and preserve valid UTF-16 pairs without host-text conversion.
pub(crate) fn inspect_quote(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let units = context
        .string_code_units(value)?
        .ok_or_else(|| RootedError::host("inspect quote requires string code units"))?;
    let quoted = super::util_inspect_shared_vm::quote_units(&units);
    Ok(context.string_units_rooted(&quoted))
}

#[path = "util_shared_vm/arguments.rs"]
mod arguments;
#[path = "util_shared_vm/ranges.rs"]
mod ranges;
#[path = "util_shared_vm/bindings.rs"]
mod bindings;

pub(crate) use arguments::{
    Accepts, ArgName, Encoding, argument_type_description, argument_type_error,
    argument_type_error_with_expected, argument_value_error, argument_value_error_inspected,
    invalid_type, invalid_value,
    require_new, require_string,
    validate_abort_signal, validate_boolean, validate_function, validate_int32,
    validate_number, validate_object, validate_optional_boolean,
    validate_encoding, validate_string, validator_type_error,
};

pub(crate) use bindings::{key_binding, symbols_binding, types_binding};
pub(crate) use ranges::{
    Decoration, out_of_range, out_of_range_message, range_error_received, validate_integer,
    validate_integer_in,
};

/// `kRejected` of `internalBinding('util')`: the `promiseDetails` state of a rejected promise.
const K_REJECTED: u32 = 2;
const ONLY_WRITABLE: u32 = 1;
const ONLY_ENUMERABLE: u32 = 2;
const ONLY_CONFIGURABLE: u32 = 4;
const SKIP_STRINGS: u32 = 8;
const SKIP_SYMBOLS: u32 = 16;

/// V8's internal utility returns string keys, excluding array indices, with
/// the requested enumerable filter. The Core internal methods own key semantics.
pub(crate) fn own_non_index_properties(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let object = args.first().copied().unwrap_or(missing);
    let flags = args
        .get(1)
        .and_then(|root| context.rooted_value(*root))
        .and_then(|value| value.as_number())
        .unwrap_or_default() as u32;
    // V8's own-only key accumulator treats proxy results as trap snapshots:
    // ALL_PROPERTIES preserves integer keys as numbers, while filtered queries
    // skip indices and only the enumerable filter consults descriptors.
    if context.proxy_target_rooted(object)?.is_some() {
        let keys = proxy_own_keys(context, object, flags)?;
        return context.array_rooted(&keys);
    }
    let mut keys = Vec::new();
    for key in context.own_non_index_keys_rooted(object, flags & ONLY_ENUMERABLE != 0)? {
        let string = context.string_text(key)?.is_some();
        if (string && flags & SKIP_STRINGS != 0) || (!string && flags & SKIP_SYMBOLS != 0) {
            continue;
        }
        if flags & (ONLY_WRITABLE | ONLY_CONFIGURABLE) != 0
            && !descriptor_selected(context, object, key, flags)?
        {
            continue;
        }
        keys.push(key);
    }
    context.array_rooted(&keys)
}

/// The own keys of a proxy, filtered by `flags` and with canonical index keys as numbers.
fn proxy_own_keys(
    context: &mut NativeContext<'_>,
    object: RootId,
    flags: u32,
) -> Result<Vec<RootId>, RootedError> {
    let mut keys = Vec::new();
    for key in context.own_keys_rooted(object)? {
        if let Some(text) = context.string_text(key)? {
            if flags & SKIP_STRINGS != 0 {
                continue;
            }
            if let Some(index) = array_index(&text) {
                if flags == 0 {
                    keys.push(context.number(f64::from(index)));
                }
                continue;
            }
        } else if flags & SKIP_SYMBOLS != 0 {
            continue;
        }
        if flags & ONLY_ENUMERABLE != 0 && !is_enumerable(context, object, key)? {
            continue;
        }
        keys.push(key);
    }
    Ok(keys)
}

/// The canonical array index spelled by `text`; `4294967295` is not an index.
fn array_index(text: &str) -> Option<u32> {
    text.parse::<u32>()
        .ok()
        .filter(|index| *index != u32::MAX && index.to_string() == text)
}

fn is_enumerable(
    context: &mut NativeContext<'_>,
    object: RootId,
    key: RootId,
) -> Result<bool, RootedError> {
    let descriptor = context.own_property_descriptor_rooted(object, key)?;
    if !context.is_object_rooted(descriptor)? {
        return Ok(false);
    }
    let enumerable = get(context, descriptor, "enumerable")?;
    context.truthy_rooted(enumerable)
}

/// Whether an own property's descriptor passes the writable and configurable filters.
fn descriptor_selected(
    context: &mut NativeContext<'_>,
    object: RootId,
    key: RootId,
    flags: u32,
) -> Result<bool, RootedError> {
    let descriptor = context.own_property_descriptor_rooted(object, key)?;
    if !context.is_object_rooted(descriptor)? {
        return Ok(false);
    }
    if flags & ONLY_WRITABLE != 0 && !writable_selected(context, descriptor)? {
        return Ok(false);
    }
    if flags & ONLY_CONFIGURABLE != 0 {
        let value = get(context, descriptor, "configurable")?;
        return context.truthy_rooted(value);
    }
    Ok(true)
}

fn writable_selected(
    context: &mut NativeContext<'_>,
    descriptor: RootId,
) -> Result<bool, RootedError> {
    let name = context.string_rooted("writable");
    let writable = context.own_property_descriptor_rooted(descriptor, name)?;
    // V8 accessors have no READ_ONLY attribute. A data property's
    // explicit writable=false is the only rejection here.
    if !context.is_object_rooted(writable)? {
        return Ok(true);
    }
    let value = get(context, writable, "value")?;
    context.truthy_rooted(value)
}

/// Inspect Core's promise slots without invoking guest properties or reactions.
pub(crate) fn promise_details(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    use quench_runtime::PromiseSnapshot;
    let promise = args.first().copied().unwrap_or_else(|| context.undefined());
    let Some(snapshot) = context.promise_snapshot_rooted(promise)? else {
        return Ok(context.undefined());
    };
    let (state, result) = match snapshot {
        PromiseSnapshot::Pending => {
            let state = context.number(0.0);
            return context.array_rooted(&[state]);
        }
        PromiseSnapshot::Fulfilled(value) => (1, value),
        PromiseSnapshot::Rejected(value) => (K_REJECTED, value),
    };
    let state = context.number(f64::from(state));
    context.array_rooted(&[state, result])
}

pub(crate) fn mark_promise_handled(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let promise = args.first().copied().unwrap_or_else(|| context.undefined());
    context.mark_promise_handled_rooted(promise)?;
    Ok(context.undefined())
}

/// Node's optional full-details argument tests literal true, not truthiness.
pub(crate) fn proxy_details(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let value = args.first().copied().unwrap_or(absent);
    let Some((target, handler)) = context.proxy_details_rooted(value)? else {
        return Ok(absent);
    };
    let full = args.len() == 1
        || args
            .get(1)
            .and_then(|value| context.rooted_value(*value))
            .is_some_and(|value| value.as_bool() == Some(true));
    if full {
        context.array_rooted(&[target, handler])
    } else {
        Ok(target)
    }
}

/// One argument returns entries alone; any second argument requests both fields.
pub(crate) fn preview_entries(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let value = args.first().copied().unwrap_or(absent);
    let Some(preview) = context.collection_preview_rooted(value)? else {
        return Ok(absent);
    };
    let entries = context.array_rooted(&preview.entries)?;
    if args.len() == 1 {
        Ok(entries)
    } else {
        let paired = context.boolean(preview.is_key_value);
        context.array_rooted(&[entries, paired])
    }
}

/// Core owns creation identity, safe prototype lookup and intrinsic class display.
pub(crate) fn constructor_name(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    Ok(context
        .constructor_name_rooted(value)?
        .unwrap_or_else(|| context.string_rooted("Object")))
}

/// External wrappers expose the stored address, without touching native memory.
pub(crate) fn external_value(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    match context.external_address_rooted(value) {
        Some(address) => Ok(context.bigint_rooted(address as i128)),
        None => {
            let error = context.type_error_rooted("Value is not an external")?;
            Err(context.throw(error))
        }
    }
}

/// The configured util.js validates the public API and owns source-map policy.
pub(crate) fn get_call_sites(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let count = args
        .first()
        .and_then(|root| context.rooted_value(*root))
        .and_then(quench_runtime::Value::as_number);
    // Match the native binding's validated frame-count domain without guest coercion.
    let Some(count) = count.filter(|n| {
        n.is_finite() && n.fract() == 0.0 && (1.0..=NODE_CALL_SITE_FRAME_LIMIT as f64).contains(n)
    }) else {
        let error = context.range_error_rooted("Invalid stack frame count")?;
        return Err(context.throw(error));
    };
    // Node's native operation drops the util.js caller frame, even when borrowed directly.
    call_sites(context, count as usize, 1)
}

/// The `count` innermost source frames past the `skip` innermost, as call-site records.
pub(crate) fn call_sites(
    context: &mut NativeContext<'_>,
    count: usize,
    skip: usize,
) -> Result<RootId, RootedError> {
    let frames = context.source_stack_frames(count + skip);
    let mut sites = Vec::with_capacity(frames.len().saturating_sub(skip));
    for frame in frames.into_iter().skip(skip) {
        let site = context.null_object_rooted()?;
        let function = context.string_units_rooted(&frame.function_name);
        let id = context.string_rooted(&frame.script_id.to_string());
        let script = context.string_rooted(&frame.script_name);
        let line = context.number(f64::from(frame.line_number));
        let column = context.number(f64::from(frame.column_number));
        for (name, value) in [
            ("functionName", function),
            ("scriptId", id),
            ("scriptName", script),
            ("lineNumber", line),
            ("columnNumber", column),
            ("column", column),
        ] {
            let key = context.string_rooted(name);
            install_members(
                context,
                site,
                &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
        sites.push(site);
    }
    context.array_rooted(&sites)
}

/// Node's native caller capture skips the immediate JavaScript activation.
pub(crate) fn get_caller_location(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    const CALLER_LOCATION_FRAME_COUNT: usize = 2;
    let mut frames = context.source_stack_frames(CALLER_LOCATION_FRAME_COUNT);
    let Some(frame) = (frames.len() == CALLER_LOCATION_FRAME_COUNT).then(|| frames.pop().unwrap())
    else {
        return Ok(context.undefined());
    };
    // An unnamed eval has no ScriptNameOrSourceURL. Do not fabricate an
    // internal bootstrap caller or a script name when no such frame exists.
    if frame.is_eval {
        return Ok(context.undefined());
    }
    let line = context.number(f64::from(frame.line_number));
    let column = context.number(f64::from(frame.column_number));
    let name = context.string_rooted(&frame.script_name);
    context.array_rooted(&[line, column, name])
}

/// Frames `isInsideNodeModules` inspects without an explicit limit (node_util.cc).
const DEFAULT_NODE_MODULES_FRAMES: usize = 10;

/// `isInsideNodeModules(frameLimit)`: whether the nearest frame outside Node's builtins
/// runs from a node_modules path.
pub(crate) fn is_inside_node_modules(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let limit = match args
        .first()
        .and_then(|value| context.rooted_value(*value))
        .and_then(|value| value.as_number())
    {
        Some(limit)
            if limit.fract() == 0.0
                && limit >= f64::from(i32::MIN)
                && limit <= f64::from(i32::MAX) =>
        {
            limit.max(0.0) as usize
        }
        _ => DEFAULT_NODE_MODULES_FRAMES,
    };
    let inside = context
        .call_stack_source_names()
        .into_iter()
        .take(limit)
        .find(|name| !name.is_empty() && !name.starts_with("node:") && !name.starts_with('<'))
        .is_some_and(|name| {
            [
                "/node_modules/",
                "\\node_modules\\",
                "/node_modules\\",
                "\\node_modules/",
            ]
            .iter()
            .any(|part| name.contains(part))
        });
    Ok(context.boolean(inside))
}

pub(crate) fn guess_handle_type(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let value = context.to_number(args.first().copied().unwrap_or(missing))?;
    let fd = quench_runtime::units::to_int32(value);
    Ok(context.number(super::fd_handle_type::guess(fd) as u8 as f64))
}

quench_runtime::snap_struct!(UtilIntrinsics {
    module,
    inspect,
    formatters,
    primordials
});
