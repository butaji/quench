//! The `Buffer` class and the module's exports: its constructor and prototype, the
//! `util.inspect` and species wiring, and the `buffer` module object.
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::host_members::{define_data, define_value};
use super::accessors::ACCESSORS;
use super::query::is_buffer_value;
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::js::node_state;
use crate::host::shared_vm::operation;

/// `Buffer.from`, `Buffer.alloc` and the other allocators.
const ALLOCATORS: [Member; 5] = [
    Member::method(
        "from",
        marked_operation!("bufferFrom"),
        MethodData::Plain,
    ),
    Member::method("of", marked_operation!("bufferOf"), MethodData::Plain),
    Member::method(
        "alloc",
        marked_operation!("bufferAlloc"),
        MethodData::Plain,
    ),
    Member::method(
        "allocUnsafe",
        marked_operation!("bufferAllocUnsafe"),
        MethodData::Plain,
    ),
    Member::method(
        "allocUnsafeSlow",
        marked_operation!("bufferAllocUnsafe"),
        MethodData::Plain,
    ),
];

/// The `Buffer.is*` predicates and the static byte queries.
const QUERIES: [Member; 6] = [
    Member::method(
        "isBuffer",
        marked_operation!("bufferIsBuffer"),
        MethodData::Plain,
    ),
    Member::method(
        "isEncoding",
        marked_operation!("bufferIsEncoding"),
        MethodData::Plain,
    ),
    Member::method(
        "byteLength",
        marked_operation!("bufferByteLength"),
        MethodData::Plain,
    ),
    Member::method(
        "compare",
        marked_operation!("bufferStaticCompare"),
        MethodData::Plain,
    ),
    Member::method(
        "concat",
        marked_operation!("bufferConcat"),
        MethodData::Plain,
    ),
    Member::method(
        "copyBytesFrom",
        marked_operation!("bufferCopyBytesFrom"),
        MethodData::Plain,
    ),
];

/// `toString`, `equals`, `compare`, `copy`, `fill` and `write` on the prototype.
const BYTE_METHODS: [Member; 6] = [
    Member::method(
        "toString",
        marked_operation!("bufferToString"),
        MethodData::Plain,
    ),
    Member::method(
        "equals",
        marked_operation!("bufferEquals"),
        MethodData::Plain,
    ),
    Member::method(
        "compare",
        marked_operation!("bufferCompare"),
        MethodData::Plain,
    ),
    Member::method("copy", marked_operation!("bufferCopy"), MethodData::Plain),
    Member::method("fill", marked_operation!("bufferFill"), MethodData::Plain),
    Member::method("write", marked_operation!("bufferWrite"), MethodData::Plain),
];

/// `toJSON`, `subarray`, `slice` and `inspect` on the prototype.
const VIEW_METHODS: [Member; 4] = [
    Member::method(
        "toJSON",
        marked_operation!("bufferToJson"),
        MethodData::Plain,
    ),
    Member::method(
        "subarray",
        marked_operation!("bufferSlice"),
        MethodData::Plain,
    ),
    Member::method("slice", marked_operation!("bufferSlice"), MethodData::Plain),
    Member::method(
        "inspect",
        marked_operation!("bufferInspect"),
        MethodData::Plain,
    ),
];

/// `indexOf`, `lastIndexOf` and `includes`, each dispatching on its search mode.
const SEARCHES: [Member; 3] = [
    Member::method(
        "indexOf",
        marked_operation!("bufferIndexOf"),
        MethodData::Index(SEARCH_FIRST as f64),
    ),
    Member::method(
        "lastIndexOf",
        marked_operation!("bufferIndexOf"),
        MethodData::Index(SEARCH_LAST as f64),
    ),
    Member::method(
        "includes",
        marked_operation!("bufferIndexOf"),
        MethodData::Index(SEARCH_INCLUDES as f64),
    ),
];

/// The `buf.swapN()` methods, each with the unit width its data carries.
const SWAPS: [Member; 3] = [
    Member::method(
        "swap16",
        marked_operation!("bufferSwap"),
        MethodData::Index(2.0),
    ),
    Member::method(
        "swap32",
        marked_operation!("bufferSwap"),
        MethodData::Index(4.0),
    ),
    Member::method(
        "swap64",
        marked_operation!("bufferSwap"),
        MethodData::Index(8.0),
    ),
];

/// The `*Slice` and `*Write` methods of each encoding, each dispatching on its encoding.
const ENCODING_METHODS: [Member; 14] = [
    Member::method(
        "asciiSlice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("ascii"),
    ),
    Member::method(
        "asciiWrite",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("ascii"),
    ),
    Member::method(
        "base64Slice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("base64"),
    ),
    Member::method(
        "base64Write",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("base64"),
    ),
    Member::method(
        "base64urlSlice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("base64url"),
    ),
    Member::method(
        "base64urlWrite",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("base64url"),
    ),
    Member::method(
        "latin1Slice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("latin1"),
    ),
    Member::method(
        "latin1Write",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("latin1"),
    ),
    Member::method(
        "hexSlice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("hex"),
    ),
    Member::method(
        "hexWrite",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("hex"),
    ),
    Member::method(
        "ucs2Slice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("ucs2"),
    ),
    Member::method(
        "ucs2Write",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("ucs2"),
    ),
    Member::method(
        "utf8Slice",
        marked_operation!("bufferEncodingSlice"),
        MethodData::Text("utf8"),
    ),
    Member::method(
        "utf8Write",
        marked_operation!("bufferEncodingWrite"),
        MethodData::Text("utf8"),
    ),
];

/// Defines the `Buffer` class: a constructor inheriting from `Uint8Array`, its statics and
/// its prototype.
pub(crate) fn build_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let buffer = c.host_constructor_named(
        operation!("bufferClassConstructor"),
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

/// `Buffer.from`, `Buffer.alloc` and the other statics, then `Buffer.poolSize`.
fn define_statics(c: &mut Context<'_>, buffer: RootId) -> Result<(), RootedError> {
    install_members(c, buffer, &ALLOCATORS, Attrs::ENUMERABLE, &[])?;
    install_members(c, buffer, &QUERIES, Attrs::ENUMERABLE, &[])?;
    let pool = c.number(POOL_SIZE);
    c.assign_named_property_rooted(buffer, quench_runtime::static_name!("poolSize"), pool)?;
    Ok(())
}

/// `Buffer.prototype`'s byte methods and views, then `toLocaleString`, which is the same
/// function as `toString`.
fn define_prototype_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    install_members(c, prototype, &BYTE_METHODS, Attrs::ENUMERABLE, &[])?;
    install_members(c, prototype, &VIEW_METHODS, Attrs::ENUMERABLE, &[])?;
    let to_string = get(c, prototype, "toString")?;
    c.assign_named_property_rooted(prototype, quench_runtime::static_name!("toLocaleString"), to_string)?; // one function, as Node assigns it
    Ok(())
}

/// `indexOf`, `lastIndexOf` and `includes`, then the `swapN` methods.
fn define_search_and_swap(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    install_members(c, prototype, &SEARCHES, Attrs::ENUMERABLE, &[])?;
    install_members(c, prototype, &SWAPS, Attrs::ENUMERABLE, &[])
}

/// The `*Slice` and `*Write` methods of each encoding.
fn define_encoding_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    install_members(c, prototype, &ENCODING_METHODS, Attrs::ENUMERABLE, &[])
}

/// The numeric readers and writers, each `UInt` one also under its `Uint` name.
fn define_numeric_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let numeric: Vec<Member> = ACCESSORS
        .iter()
        .enumerate()
        .map(|(index, accessor)| {
            Member::method(
                accessor.name,
                marked_operation!("bufferNumeric"),
                MethodData::Index(index as f64),
            )
        })
        .collect();
    install_members(c, prototype, &numeric, Attrs::ENUMERABLE, &[])?;
    // Node aliases each `UInt` accessor as `Uint`: the same function under a second name.
    for accessor in ACCESSORS.iter().filter(|accessor| accessor.name.contains("UInt")) {
        let function = get(c, prototype, accessor.name)?;
        define_value(
            c,
            prototype,
            &accessor.name.replace("UInt", "Uint"),
            function,
            Attrs::ENUMERABLE,
        )?;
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
        operation!("bufferInspect"),
        "inspect",
    )?;
    define_data(c, prototype, &[(Key::Rooted(custom), inspect)], Attrs::ENUMERABLE)?;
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
        operation!("bufferFastConstructor"),
        "FastBuffer",
    )?;
    let retained = c.retain(fast)?;
    node_state(c).borrow_mut().apis.builtin_cache.insert(
        crate::modules::buffer_shared_vm::FAST_BUFFER_CONSTRUCTOR.to_owned(),
        retained,
    );
    c.set_prototype_rooted(fast, uint8)?;
    define_data(c, fast, &[(Key::Name("prototype"), prototype)], Attrs::of(&[]))?;
    let species = get(c, util, "species")?;
    let getter = Member::Accessor(Accessor {
        key: Key::Rooted(species),
        getter: marked_operation!("streamConstant"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Bare,
    });
    install_members(c, buffer, &[getter], Attrs::CONFIGURABLE, &[fast])?;
    Ok(())
}

/// `buf.parent` and `buf.offset` (deprecated aliases of `buffer` and `byteOffset`).
fn define_buffer_aliases(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, target) in [("parent", "buffer"), ("offset", "byteOffset")] {
        let data = c.string_rooted(target);
        let alias = Member::Accessor(Accessor {
            key: Key::Name(name),
            getter: marked_operation!("bufferAliasGet"),
            setter: None,
            getter_data: MethodData::Capture(0),
            setter_data: MethodData::Plain,
            naming: AccessorName::Bare,
        });
        install_members(c, prototype, &[alias], Attrs::ENUMERABLE, &[data])?;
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
    c.assign_named_property_rooted(module, quench_runtime::static_name!("Buffer"), buffer)?;
    let slow = c.host_function_named(
        operation!("bufferSlowBuffer"),
        "SlowBuffer",
    )?;
    c.assign_named_property_rooted(module, quench_runtime::static_name!("SlowBuffer"), slow)?;
    let max_length = c.number(MAX_LENGTH);
    let max_string = c.number(Context::MAX_STRING_CODE_UNITS as f64);
    c.assign_named_property_rooted(module, quench_runtime::static_name!("kMaxLength"), max_length)?;
    c.assign_named_property_rooted(module, quench_runtime::static_name!("kStringMaxLength"), max_string)?;
    let constants = c.object_rooted()?;
    c.assign_named_property_rooted(constants, quench_runtime::static_name!("MAX_LENGTH"), max_length)?;
    c.assign_named_property_rooted(constants, quench_runtime::static_name!("MAX_STRING_LENGTH"), max_string)?;
    c.assign_named_property_rooted(module, quench_runtime::static_name!("constants"), constants)?;
    let inspect_max = c.number(INSPECT_MAX_BYTES as f64);
    c.assign_named_property_rooted(module, quench_runtime::static_name!("INSPECT_MAX_BYTES"), inspect_max)?;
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
