//! The `Buffer` class and the module's exports: its constructor and prototype, the
//! `util.inspect` and species wiring, and the `buffer` module object.
use super::accessors::ACCESSORS;
use super::query::is_buffer_value;
use super::*;
use crate::modules::js::node_state;
use quench_runtime::HostFunctionId;

/// The `buf.swapN()` methods, each with the unit width its data carries.
const SWAP_WIDTHS: [(&str, f64); 3] = [("swap16", 2.0), ("swap32", 4.0), ("swap64", 8.0)];

/// Defines the `Buffer` class: a constructor inheriting from `Uint8Array`, its statics and
/// its prototype.
pub(crate) fn build_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let buffer = c.host_constructor_named(
        crate::host::shared_vm::operation!("bufferClassConstructor"),
        "Buffer",
    )?;
    let prototype = get(c, buffer, "prototype")?;
    let global = c.global_root()?;
    let uint8 = get(c, global, "Uint8Array")?;
    let uint8_prototype = get(c, uint8, "prototype")?;
    c.set_prototype_rooted(buffer, uint8)?;
    c.set_prototype_rooted(prototype, uint8_prototype)?;
    define_statics(c, buffer)?;
    define_prototype_methods(c, prototype)?;
    define_search_and_swap(c, prototype)?;
    define_encoding_methods(c, prototype)?;
    define_numeric_accessors(c, prototype)?;
    let util = get(c, global, "Symbol")?;
    define_inspect_symbol(c, util, prototype)?;
    define_species(c, buffer, prototype, uint8, util)?;
    define_buffer_aliases(c, prototype)?;
    Ok(buffer)
}

/// Defines `name` on `target` as a host function over `operation`, with `data` when given.
fn define_method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: HostFunctionId,
    data: Option<RootId>,
) -> Result<RootId, RootedError> {
    let function = match data {
        Some(data) => c.host_function_named_with_data(operation, name, data)?,
        None => c.host_function_named(operation, name)?,
    };
    // Node assigns its Buffer methods, so they are ordinary enumerable data properties.
    let key = c.string_rooted(name);
    c.define_data_property_rooted(target, key, function, true, true, true)?;
    Ok(function)
}

/// `Buffer.from`, `Buffer.alloc` and the other statics, then `Buffer.poolSize`.
fn define_statics(c: &mut Context<'_>, buffer: RootId) -> Result<(), RootedError> {
    define_allocators(c, buffer)?;
    define_queries(c, buffer)?;
    let pool = c.number(POOL_SIZE);
    c.assign_named_property_rooted(buffer, "poolSize", pool)?;
    Ok(())
}

/// The `Buffer.from` and `Buffer.alloc` families.
fn define_allocators(c: &mut Context<'_>, buffer: RootId) -> Result<(), RootedError> {
    for (name, operation_name) in [
        (
            "from",
            crate::host::shared_vm::marked_operation!("bufferFrom"),
        ),
        ("of", crate::host::shared_vm::marked_operation!("bufferOf")),
        (
            "alloc",
            crate::host::shared_vm::marked_operation!("bufferAlloc"),
        ),
        (
            "allocUnsafe",
            crate::host::shared_vm::marked_operation!("bufferAllocUnsafe"),
        ),
        (
            "allocUnsafeSlow",
            crate::host::shared_vm::marked_operation!("bufferAllocUnsafe"),
        ),
    ] {
        define_method(c, buffer, name, operation_name.id(), None)?;
    }
    Ok(())
}

/// The `Buffer.is*` predicates and the static byte queries.
fn define_queries(c: &mut Context<'_>, buffer: RootId) -> Result<(), RootedError> {
    for (name, operation_name) in [
        (
            "isBuffer",
            crate::host::shared_vm::marked_operation!("bufferIsBuffer"),
        ),
        (
            "isEncoding",
            crate::host::shared_vm::marked_operation!("bufferIsEncoding"),
        ),
        (
            "byteLength",
            crate::host::shared_vm::marked_operation!("bufferByteLength"),
        ),
        (
            "compare",
            crate::host::shared_vm::marked_operation!("bufferStaticCompare"),
        ),
        (
            "concat",
            crate::host::shared_vm::marked_operation!("bufferConcat"),
        ),
        (
            "copyBytesFrom",
            crate::host::shared_vm::marked_operation!("bufferCopyBytesFrom"),
        ),
    ] {
        define_method(c, buffer, name, operation_name.id(), None)?;
    }
    Ok(())
}

/// `Buffer.prototype`'s byte methods and views, then `toLocaleString`, which is the same
/// function as `toString`.
fn define_prototype_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_byte_methods(c, prototype)?;
    define_view_methods(c, prototype)?;
    let to_string = get(c, prototype, "toString")?;
    c.assign_named_property_rooted(prototype, "toLocaleString", to_string)?; // one function, as Node assigns it
    Ok(())
}

/// `toString`, `equals`, `compare`, `copy`, `fill` and `write` on the prototype.
fn define_byte_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, operation_name) in [
        (
            "toString",
            crate::host::shared_vm::marked_operation!("bufferToString"),
        ),
        (
            "equals",
            crate::host::shared_vm::marked_operation!("bufferEquals"),
        ),
        (
            "compare",
            crate::host::shared_vm::marked_operation!("bufferCompare"),
        ),
        (
            "copy",
            crate::host::shared_vm::marked_operation!("bufferCopy"),
        ),
        (
            "fill",
            crate::host::shared_vm::marked_operation!("bufferFill"),
        ),
        (
            "write",
            crate::host::shared_vm::marked_operation!("bufferWrite"),
        ),
    ] {
        define_method(c, prototype, name, operation_name.id(), None)?;
    }
    Ok(())
}

/// `toJSON`, `subarray`, `slice` and `inspect` on the prototype.
fn define_view_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, operation_name) in [
        (
            "toJSON",
            crate::host::shared_vm::marked_operation!("bufferToJson"),
        ),
        (
            "subarray",
            crate::host::shared_vm::marked_operation!("bufferSlice"),
        ),
        (
            "slice",
            crate::host::shared_vm::marked_operation!("bufferSlice"),
        ),
        (
            "inspect",
            crate::host::shared_vm::marked_operation!("bufferInspect"),
        ),
    ] {
        define_method(c, prototype, name, operation_name.id(), None)?;
    }
    Ok(())
}

/// `indexOf`, `lastIndexOf` and `includes`, then the `swapN` methods.
fn define_search_and_swap(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, mode) in [
        ("indexOf", SEARCH_FIRST),
        ("lastIndexOf", SEARCH_LAST),
        ("includes", SEARCH_INCLUDES),
    ] {
        let data = c.number(f64::from(mode));
        define_method(
            c,
            prototype,
            name,
            crate::host::shared_vm::operation!("bufferIndexOf"),
            Some(data),
        )?;
    }
    for (name, width) in SWAP_WIDTHS {
        let data = c.number(width);
        define_method(
            c,
            prototype,
            name,
            crate::host::shared_vm::operation!("bufferSwap"),
            Some(data),
        )?;
    }
    Ok(())
}

/// The `*Slice` and `*Write` methods of each encoding.
fn define_encoding_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for encoding in [
        "ascii",
        "base64",
        "base64url",
        "latin1",
        "hex",
        "ucs2",
        "utf8",
    ] {
        let data = c.string_rooted(encoding);
        define_method(
            c,
            prototype,
            &format!("{encoding}Slice"),
            crate::host::shared_vm::operation!("bufferEncodingSlice"),
            Some(data),
        )?;
        define_method(
            c,
            prototype,
            &format!("{encoding}Write"),
            crate::host::shared_vm::operation!("bufferEncodingWrite"),
            Some(data),
        )?;
    }
    Ok(())
}

/// The numeric readers and writers, each `UInt` one also under its `Uint` name.
fn define_numeric_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (index, accessor) in ACCESSORS.iter().enumerate() {
        let data = c.number(index as f64);
        let function = define_method(
            c,
            prototype,
            accessor.name,
            crate::host::shared_vm::operation!("bufferNumeric"),
            Some(data),
        )?;
        // Node aliases each `UInt` accessor as `Uint`: the same function under a second name.
        if accessor.name.contains("UInt") {
            let alias = c.string_rooted(&accessor.name.replace("UInt", "Uint"));
            c.define_data_property_rooted(prototype, alias, function, true, true, true)?;
        }
    }
    Ok(())
}

/// `buf[Symbol.for('nodejs.util.inspect.custom')]`.
fn define_inspect_symbol(
    c: &mut Context<'_>,
    util: RootId,
    prototype: RootId,
) -> Result<(), RootedError> {
    let registry = get(c, util, "for")?;
    let custom = c.string_rooted("nodejs.util.inspect.custom");
    let custom = c.call_rooted(registry, util, &[custom])?;
    let inspect = c.host_function_named(
        crate::host::shared_vm::operation!("bufferInspect"),
        "inspect",
    )?;
    c.define_data_property_rooted(prototype, custom, inspect, true, true, true)?;
    Ok(())
}

/// `Buffer[Symbol.species]` is `FastBuffer`, which typed-array methods construct without
/// `Buffer()`'s deprecation; the two share one prototype.
fn define_species(
    c: &mut Context<'_>,
    buffer: RootId,
    prototype: RootId,
    uint8: RootId,
    util: RootId,
) -> Result<(), RootedError> {
    let fast = c.host_constructor_named(
        crate::host::shared_vm::operation!("bufferFastConstructor"),
        "FastBuffer",
    )?;
    let retained = c.retain(fast)?;
    node_state(c).borrow_mut().apis.builtin_cache.insert(
        crate::modules::buffer_shared_vm::FAST_BUFFER_CONSTRUCTOR.to_owned(),
        retained,
    );
    c.set_prototype_rooted(fast, uint8)?;
    c.define_named_data_property_rooted(fast, "prototype", prototype, false, false, false)?;
    let species_getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("streamConstant"),
        "get",
        fast,
    )?;
    let species = get(c, util, "species")?;
    let descriptor = c.null_object_rooted()?;
    c.assign_named_property_rooted(descriptor, "get", species_getter)?;
    let yes = c.boolean(true);
    c.assign_named_property_rooted(descriptor, "configurable", yes)?;
    c.define_property_descriptor_rooted(buffer, species, descriptor)?;
    Ok(())
}

/// `buf.parent` and `buf.offset` (deprecated aliases of `buffer` and `byteOffset`).
fn define_buffer_aliases(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, target) in [("parent", "buffer"), ("offset", "byteOffset")] {
        let data = c.string_rooted(target);
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("bufferAliasGet"),
            "get",
            data,
        )?;
        let descriptor = c.null_object_rooted()?;
        c.assign_named_property_rooted(descriptor, "get", getter)?;
        let yes = c.boolean(true);
        c.assign_named_property_rooted(descriptor, "enumerable", yes)?;
        c.assign_named_property_rooted(descriptor, "configurable", yes)?;
        let key = c.string_rooted(name);
        c.define_property_descriptor_rooted(prototype, key, descriptor)?;
    }
    Ok(())
}

/// `buf[util.inspect.custom]()`: `<Buffer 01 02 ... N more bytes>`.
pub(crate) fn inspect(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let bytes = c.view_bytes_rooted(this).unwrap_or_default();
    let shown = bytes.len().min(INSPECT_MAX_BYTES);
    let mut text = bytes[..shown]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    let rest = bytes.len() - shown;
    if rest > 0 {
        text.push_str(&format!(
            " ... {rest} more byte{}",
            if rest > 1 { "s" } else { "" }
        ));
    }
    let name = if is_buffer_value(c, this)? {
        "Buffer"
    } else {
        "Uint8Array"
    };
    let text = if text.is_empty() {
        format!("<{name} >")
    } else {
        format!("<{name} {text}>")
    };
    Ok(c.string_rooted(&text))
}

/// `buf.parent` and `buf.offset` (deprecated aliases of `buffer` and `byteOffset`); the data
/// names the property.
pub(crate) fn alias_get(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    if !is_buffer_value(c, this)? {
        return Ok(c.undefined());
    }
    let data = c.host_function_data()?;
    let name = c.string_text(data)?.unwrap_or_default();
    get(c, this, &name)
}

/// `SlowBuffer(size)` (deprecated): an unpooled Buffer.
pub(crate) fn slow_buffer(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    alloc_unsafe(c, this, args)
}

/// The `buffer` module's exports.
pub(crate) fn exports(c: &mut Context<'_>, buffer: RootId) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    c.assign_named_property_rooted(module, "Buffer", buffer)?;
    let slow = c.host_function_named(
        crate::host::shared_vm::operation!("bufferSlowBuffer"),
        "SlowBuffer",
    )?;
    c.assign_named_property_rooted(module, "SlowBuffer", slow)?;
    let max_length = c.number(MAX_LENGTH);
    let max_string = c.number(Context::MAX_STRING_CODE_UNITS as f64);
    c.assign_named_property_rooted(module, "kMaxLength", max_length)?;
    c.assign_named_property_rooted(module, "kStringMaxLength", max_string)?;
    let constants = c.object_rooted()?;
    c.assign_named_property_rooted(constants, "MAX_LENGTH", max_length)?;
    c.assign_named_property_rooted(constants, "MAX_STRING_LENGTH", max_string)?;
    c.assign_named_property_rooted(module, "constants", constants)?;
    let inspect_max = c.number(INSPECT_MAX_BYTES as f64);
    c.assign_named_property_rooted(module, "INSPECT_MAX_BYTES", inspect_max)?;
    let binding = binding::binding(c)?;
    for name in ["atob", "btoa", "isUtf8", "isAscii", "isLatin1"] {
        let value = get(c, binding, name)?;
        c.assign_named_property_rooted(module, name, value)?;
    }
    let (blob, file) = crate::modules::blob_shared_vm::classes(c)?;
    let resolve = crate::modules::blob_shared_vm::resolve_object_url_function(c)?;
    for (name, value) in [
        ("Blob", blob),
        ("resolveObjectURL", resolve),
        ("File", file),
    ] {
        c.assign_named_property_rooted(module, name, value)?;
    }
    Ok(module)
}
