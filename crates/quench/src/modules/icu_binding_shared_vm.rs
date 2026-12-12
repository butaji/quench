//! Native ICU handles consumed by Node's canonical encoding policy.
use super::text_decoder_icu::Converter;
use crate::host::NodeHost;
use crate::modules::js::weak_position;
use crate::modules::js::{Context, FOURTH_ARGUMENT, THIRD_ARGUMENT, define, node_state};
use quench_runtime::{BuiltinData, HostFunctionId, HostWeakRoot, RootId, RootedError, Runtime};
const FLUSH: u32 = 1;
const FATAL: u32 = 2;
const IGNORE_BOM: u32 = 4;
#[derive(Default)]
pub(crate) struct State {
    entries: Vec<Entry>,
}
struct Entry {
    identity: HostWeakRoot,
    converter: Converter,
}

/// Defines the binding's host function `op` on `target` as `name`, with a `length` of zero.
fn define_host_function(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    op: HostFunctionId,
) -> Result<(), RootedError> {
    let f = c.host_function(op)?;
    let key = c.string_rooted("name");
    let value = c.string_rooted(name);
    c.define_data_property_rooted(f, key, value, false, false, true)?;
    let key = c.string_rooted("length");
    let zero = c.number(0.0);
    c.define_data_property_rooted(f, key, zero, false, false, true)?;
    define(c, target, name, f)?;
    Ok(())
}

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    const CACHE: &str = "\0binding:icu";
    let shared = node_state(c);
    if let Some(value) = shared.borrow().apis.builtin_cache.get(CACHE).copied() {
        return Ok(value);
    }
    let result = c.object_rooted()?;
    for (name, op) in [
        (
            "getConverter",
            crate::host::shared_vm::operation!("icuGetConverter"),
        ),
        ("decode", crate::host::shared_vm::operation!("icuDecode")),
        (
            "getStringWidth",
            crate::host::shared_vm::operation!("icuStringWidth"),
        ),
        (
            "transcode",
            crate::host::shared_vm::operation!("icuTranscode"),
        ),
        (
            "icuErrName",
            crate::host::shared_vm::operation!("icuErrorName"),
        ),
    ] {
        define_host_function(c, result, name, op)?;
    }
    let retained = c.retain(result)?;
    shared
        .borrow_mut()
        .builtin_cache
        .insert(CACHE.into(), retained);
    Ok(result)
}
pub(crate) fn prune(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let dead = shared
        .borrow()
        .modules
        .icu_converters
        .entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| (!runtime.host_weak_root_is_live(e.identity)).then_some(i))
        .collect::<Vec<_>>();
    for i in dead.into_iter().rev() {
        let entry = shared.borrow_mut().modules.icu_converters.entries.remove(i);
        runtime.release_host_weak_root(entry.identity);
    }
}
pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let entries = std::mem::take(&mut shared.borrow_mut().modules.icu_converters.entries);
    for entry in entries {
        runtime.release_host_weak_root(entry.identity);
    }
}
/// Drops the converter entries whose JavaScript objects have been collected.
fn prune_converters(c: &mut Context<'_>) {
    let shared = node_state(c);
    let identities = shared
        .borrow()
        .modules
        .icu_converters
        .entries
        .iter()
        .map(|e| e.identity)
        .collect::<Vec<_>>();
    let dead = identities
        .iter()
        .enumerate()
        .filter_map(|(i, id)| c.resolve_host_weak_root(*id).is_none().then_some(i))
        .collect::<Vec<_>>();
    for i in dead.into_iter().rev() {
        let e = shared.borrow_mut().modules.icu_converters.entries.remove(i);
        c.release_host_weak_root(e.identity);
    }
}
pub(crate) fn get_converter(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let name = c.to_string(args[0])?;
    let flags = c.to_number(args[1])? as u32;
    let Ok(converter) = Converter::new(&name, flags & FATAL != 0, flags & IGNORE_BOM != 0) else {
        return Ok(c.undefined());
    };
    prune_converters(c);
    let object = c.object_rooted()?;
    let identity = c.host_weak_root(object)?;
    let shared = node_state(c);
    shared
        .borrow_mut()
        .modules
        .icu_converters
        .entries
        .push(Entry {
            identity,
            converter,
        });
    Ok(object)
}
pub(crate) fn decode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args[0];
    let Some(BuiltinData::Bytes { bytes, .. }) = c.builtin_data_rooted(args[1])? else {
        return Err(throw_type_error(
            c,
            "The \"list\" argument must be an instance of SharedArrayBuffer, ArrayBuffer or ArrayBufferView.",
            crate::modules::codes::INVALID_ARG_TYPE,
        ));
    };
    let flags = c.to_number(args[THIRD_ARGUMENT])? as u32;
    let shared = node_state(c);
    let identities = shared
        .borrow()
        .modules
        .icu_converters
        .entries
        .iter()
        .map(|e| e.identity)
        .collect::<Vec<_>>();
    let owner = weak_position(c, identities, handle)?;
    let i = owner.ok_or_else(|| RootedError::host("ICU converter handle is not live"))?;
    let result = shared.borrow_mut().modules.icu_converters.entries[i]
        .converter
        .decode(&bytes, flags & FLUSH != 0);
    match result {
        Ok(units) => Ok(c.string_units_rooted(&units)),
        Err(()) => {
            let encoding = c.to_string(args[FOURTH_ARGUMENT])?;
            Err(throw_type_error(
                c,
                &format!("The encoded data was not valid for encoding {encoding}"),
                crate::modules::codes::ENCODING_INVALID_ENCODED_DATA,
            ))
        }
    }
}

/// A thrown `TypeError` carrying a Node error code.
fn throw_type_error(c: &mut Context<'_>, message: &str, code: &'static str) -> RootedError {
    let error = match c.type_error_rooted(message) {
        Ok(error) => error,
        Err(error) => return error,
    };
    if let Err(error) = super::node_errors_shared_vm::decorate_type_error(c, error, code) {
        return error;
    }
    c.throw(error)
}
pub(crate) fn string_width(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let units = c
        .string_code_units(args[0])?
        .ok_or_else(|| RootedError::host("ICU width requires a string"))?;
    let boolean = |c: &Context<'_>, i| {
        args.get(i)
            .and_then(|r| c.rooted_value(*r))
            .and_then(|v| v.as_bool())
    };
    let width = super::text_decoder_icu::string_width(
        &units,
        boolean(c, 1) == Some(true),
        boolean(c, THIRD_ARGUMENT) != Some(false),
    );
    Ok(c.number(f64::from(width)))
}
pub(crate) fn transcode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(BuiltinData::Bytes { bytes, .. }) = c.builtin_data_rooted(args[0])? else {
        return Err(RootedError::host("ICU transcode requires a byte view"));
    };
    let from = c.to_string(args[1])?;
    let to = c.to_string(args[THIRD_ARGUMENT])?;
    match super::text_decoder_icu::transcode(&bytes, &from, &to) {
        Ok(bytes) => super::buffer_shared_vm::from_bytes(c, &bytes),
        Err(status) => Ok(c.number(f64::from(status))),
    }
}
pub(crate) fn error_name(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let status = c.to_number(args[0])? as i32;
    Ok(c.string_rooted(&super::text_decoder_icu::status_name(status)))
}

crate::host::startup_snapshot::host_snap_empty!(State { entries } "an ICU converter");
