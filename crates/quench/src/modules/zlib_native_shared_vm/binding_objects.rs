//! The `internalBinding('zlib')` object: the handle constructors with their stream methods,
//! and the functions lib/zlib.js calls directly.
use super::*;

/// Builds the binding object over a fresh `WeakMap` that holds the live handles.
pub(super) fn build(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let weak = get(c, global, "WeakMap")?;
    let proto = get(c, weak, "prototype")?;
    let set = get(c, proto, "set")?;
    let map = c.construct_rooted(weak, weak, &[])?;
    let api = c.null_object_rooted()?;
    define(c, api, "handles", map)?;
    define(c, api, "set", set)?;
    let result = c.object_rooted()?;
    define_constructors(c, api, result)?;
    let crc32 = c.host_function_named(
        crate::host::shared_vm::operation!("zlibNativeCrc32"),
        "crc32",
    )?;
    define(c, result, "crc32", crc32)?;
    let version = c.string_rooted(&super::super::zlib_native_codec::version());
    define(c, result, "ZLIB_VERSION", version)?;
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
        define(c, result, name, ctor)?;
    }
    Ok(())
}

/// Binds the six stream methods of a handle prototype to `api`.
fn define_methods(c: &mut Context<'_>, proto: RootId, api: RootId) -> Result<(), RootedError> {
    for (name, op) in [
        (
            "write",
            crate::host::shared_vm::operation!("zlibNativeWrite"),
        ),
        (
            "writeSync",
            crate::host::shared_vm::operation!("zlibNativeWriteSync"),
        ),
        (
            "close",
            crate::host::shared_vm::operation!("zlibNativeClose"),
        ),
        ("init", crate::host::shared_vm::operation!("zlibNativeInit")),
        (
            "params",
            crate::host::shared_vm::operation!("zlibNativeParams"),
        ),
        (
            "reset",
            crate::host::shared_vm::operation!("zlibNativeReset"),
        ),
    ] {
        let f = c.host_function_named_with_data(op, name, api)?;
        define(c, proto, name, f)?;
    }
    Ok(())
}
