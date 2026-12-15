//! The `internalBinding('zlib')` object: the handle constructors with their stream methods,
//! and the functions lib/zlib.js calls directly.
use super::*;
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, Method, MethodData, install_members,
};

/// Builds the binding object over a fresh `WeakMap` that holds the live handles.
pub(super) fn build(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let weak = get(c, global, "WeakMap")?;
    let proto = get(c, weak, "prototype")?;
    let set = get(c, proto, "set")?;
    let map = c.construct_rooted(weak, weak, &[])?;
    let api = c.null_object_rooted()?;
    install_members(
        c,
        api,
        &[Member::Data(Key::Name("handles"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[map],
    )?;
    install_members(
        c,
        api,
        &[Member::Data(Key::Name("set"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[set],
    )?;
    let result = c.object_rooted()?;
    define_constructors(c, api, result)?;
    let crc32 = c.host_function_named(
        crate::host::shared_vm::operation!("zlibNativeCrc32"),
        "crc32",
    )?;
    install_members(
        c,
        result,
        &[Member::Data(Key::Name("crc32"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[crc32],
    )?;
    let version = c.string_rooted(&super::super::zlib_native_codec::version());
    install_members(
        c,
        result,
        &[Member::Data(Key::Name("ZLIB_VERSION"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[version],
    )?;
    Ok(result)
}

/// Defines the five handle constructors on `result`, each with its methods bound to `api`.
fn define_constructors(
    c: &mut Context<'_>,
    api: RootId,
    result: RootId,
) -> Result<(), RootedError> {
    let constructors = [
        ("Zlib", crate::host::shared_vm::marked_operation!("Zlib")),
        (
            "ZstdCompress",
            crate::host::shared_vm::marked_operation!("ZstdCompress"),
        ),
        (
            "ZstdDecompress",
            crate::host::shared_vm::marked_operation!("ZstdDecompress"),
        ),
        (
            "BrotliEncoder",
            crate::host::shared_vm::marked_operation!("BrotliEncoder"),
        ),
        (
            "BrotliDecoder",
            crate::host::shared_vm::marked_operation!("BrotliDecoder"),
        ),
    ];
    for (name, operation) in constructors {
        let ctor = c.host_constructor_with_data(operation.id(), api)?;
        let proto = get(c, ctor, "prototype")?;
        define_methods(c, proto, api)?;
        let member = Member::Data(Key::Name(name), DataValue::Capture(0));
        install_members(c, result, &[member], Attrs::ENUMERABLE, &[ctor])?;
    }
    Ok(())
}

/// Binds the six stream methods of a handle prototype to `api`.
fn define_methods(c: &mut Context<'_>, proto: RootId, api: RootId) -> Result<(), RootedError> {
    let members = [
        (
            "write",
            crate::host::shared_vm::marked_operation!("zlibNativeWrite"),
        ),
        (
            "writeSync",
            crate::host::shared_vm::marked_operation!("zlibNativeWriteSync"),
        ),
        (
            "close",
            crate::host::shared_vm::marked_operation!("zlibNativeClose"),
        ),
        (
            "init",
            crate::host::shared_vm::marked_operation!("zlibNativeInit"),
        ),
        (
            "params",
            crate::host::shared_vm::marked_operation!("zlibNativeParams"),
        ),
        (
            "reset",
            crate::host::shared_vm::marked_operation!("zlibNativeReset"),
        ),
    ]
    .map(|(name, op)| Member::Method(Method::named(name, op, MethodData::Capture(0))));
    install_members(c, proto, &members, Attrs::ENUMERABLE, &[api])
}
