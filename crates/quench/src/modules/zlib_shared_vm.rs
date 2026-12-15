//! The `zlib` module (lib/zlib.js): compression `Transform` streams over the handles of
//! `internalBinding('zlib')`, their one-shot buffer forms, `crc32` and the constant tables.
//!
//! A stream keeps its codec state where Node keeps it: a binding handle in `_handle`, the
//! output window in `_outBuffer`/`_outOffset`, and the handle's progress (`availInBefore`,
//! `availOutBefore`, `inOff`, `flushFlag`) on the handle itself.

use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attr, Attrs, DataValue, FunctionName, Key, Member, Method, MethodData,
    install_members,
};
use crate::modules::js::{Context, Outcome, call_method, get, put};
use crate::modules::stream_shared_vm::inherit;
use crate::modules::zlib_constants as constants;
use quench_runtime::{RootId, RootedError};

use self::buffers::flush_buffers;
use self::families::Family;
use self::tables::{CODES, CONVENIENCE, FACTORIES, PUBLIC_CLASSES, UNEXPORTED_CONSTANTS};

#[path = "zlib_shared_vm/base.rs"]
mod base;
#[path = "zlib_shared_vm/buffers.rs"]
mod buffers;
#[path = "zlib_shared_vm/construct.rs"]
mod construct;
#[path = "zlib_shared_vm/construct_zlib.rs"]
mod construct_zlib;
#[path = "zlib_shared_vm/families.rs"]
mod families;
#[path = "zlib_shared_vm/one_shot.rs"]
mod one_shot;
#[path = "zlib_shared_vm/processing.rs"]
mod processing;
#[path = "zlib_shared_vm/prototype.rs"]
mod prototype;
#[path = "zlib_shared_vm/tables.rs"]
mod tables;
#[path = "zlib_shared_vm/validation.rs"]
mod validation;

pub(crate) use construct::{construct, construct_abstract};
pub(crate) use one_shot::{
    async_wrapper, buffer_on_data, buffer_on_end, buffer_on_error, crc32, factory, sync_wrapper,
};
pub(crate) use processing::{on_error, process_callback, resume_on_read, sync_on_error};
pub(crate) use prototype::{
    bytes_read, close, closed, destroy, final_, flush, flush_last, params, params_after_flush,
    process_chunk_method, reset, set_bytes_read, transform,
};

const MODULE_CACHE: &str = "\0builtin:zlib";

/// The module's fixed roots, each kept in the builtin cache under its own key.
#[derive(Clone, Copy)]
enum Internal {
    /// `kFlushFlag`: the flush a zero-length chunk from `flush()` carries.
    FlushFlag,
    /// `kError`: the error the handle reported.
    Error,
    /// `kFlushBuffers`: one zero-length chunk per zlib flush flag, indexed by the flag.
    FlushBuffers,
    /// `processCallback`, the handle's write completion.
    ProcessCallback,
    /// `zlibOnError`, the handle's error report.
    OnError,
    BufferOnData,
    BufferOnError,
    BufferOnEnd,
}

impl Internal {
    const ALL: [Self; 8] = [
        Self::FlushFlag,
        Self::Error,
        Self::FlushBuffers,
        Self::ProcessCallback,
        Self::OnError,
        Self::BufferOnData,
        Self::BufferOnError,
        Self::BufferOnEnd,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::FlushFlag => "\0zlib:kFlushFlag",
            Self::Error => "\0zlib:kError",
            Self::FlushBuffers => "\0zlib:kFlushBuffers",
            Self::ProcessCallback => "\0zlib:processCallback",
            Self::OnError => "\0zlib:zlibOnError",
            Self::BufferOnData => "\0zlib:zlibBufferOnData",
            Self::BufferOnError => "\0zlib:zlibBufferOnError",
            Self::BufferOnEnd => "\0zlib:zlibBufferOnEnd",
        }
    }

    fn make(self, c: &mut Context<'_>) -> Outcome {
        let function =
            |c: &mut Context<'_>, operation: quench_runtime::HostFunctionId, name: &str| {
                c.host_function_named(operation, name)
            };
        match self {
            Self::FlushFlag => Ok(c.symbol_rooted(Some("kFlushFlag"))),
            Self::Error => Ok(c.symbol_rooted(Some("kError"))),
            Self::FlushBuffers => flush_buffers(c),
            Self::ProcessCallback => function(
                c,
                crate::host::shared_vm::operation!("zlibProcessCallback"),
                "processCallback",
            ),
            Self::OnError => function(
                c,
                crate::host::shared_vm::operation!("zlibOnError"),
                "zlibOnError",
            ),
            Self::BufferOnData => function(
                c,
                crate::host::shared_vm::operation!("zlibBufferOnData"),
                "zlibBufferOnData",
            ),
            Self::BufferOnError => function(
                c,
                crate::host::shared_vm::operation!("zlibBufferOnError"),
                "zlibBufferOnError",
            ),
            Self::BufferOnEnd => function(
                c,
                crate::host::shared_vm::operation!("zlibBufferOnEnd"),
                "zlibBufferOnEnd",
            ),
        }
    }
}

fn internal(c: &mut Context<'_>, which: Internal) -> Outcome {
    let shared = crate::modules::js::node_state(c);
    let found = shared.borrow().apis.builtin_cache.get(which.key()).copied();
    found.ok_or_else(|| RootedError::host("zlib module is not initialized"))
}

// ---------------------------------------------------------------------------------------
// The module
// ---------------------------------------------------------------------------------------

fn abstract_class(c: &mut Context<'_>, name: &str, parent: RootId) -> Outcome {
    let constructor =
        c.host_constructor_named(crate::host::shared_vm::operation!("zlibAbstract"), name)?;
    inherit(c, constructor, parent)?;
    Ok(constructor)
}

/// `ZlibBase`, with the members every compression stream shares.
fn base_class(c: &mut Context<'_>, transform: RootId) -> Outcome {
    let base = abstract_class(c, "ZlibBase", transform)?;
    let prototype = get(c, base, "prototype")?;
    base_accessors(c, prototype)?;
    base_methods(c, prototype)?;
    Ok(base)
}

/// `ZlibBase.prototype._closed`: a getter named `get`.
const CLOSED_ACCESSOR: [Member; 1] = [Member::Accessor(Accessor {
    key: Key::Name("_closed"),
    getter: crate::host::shared_vm::marked_operation!("zlibClosed"),
    setter: None,
    getter_data: MethodData::Plain,
    setter_data: MethodData::Plain,
    naming: AccessorName::Bare,
})];

/// The deprecated `bytesRead` accessor; its getter and setter are both named `deprecated`.
const BYTES_READ_ACCESSOR: [Member; 1] = [Member::Accessor(Accessor {
    key: Key::Name("bytesRead"),
    getter: crate::host::shared_vm::marked_operation!("zlibBytesRead"),
    setter: Some(crate::host::shared_vm::marked_operation!(
        "zlibSetBytesRead"
    )),
    getter_data: MethodData::Capture(0),
    setter_data: MethodData::Capture(1),
    naming: AccessorName::Exact("deprecated"),
})];

/// `Zlib.prototype.params`, `zlib.crc32` and the other functions named as their keys.
const PARAMS_METHOD: [Member; 1] = [Member::method(
    "params",
    crate::host::shared_vm::marked_operation!("zlibParams"),
    MethodData::Plain,
)];

/// `zlib.crc32`.
const CRC32_METHOD: [Member; 1] = [Member::method(
    "crc32",
    crate::host::shared_vm::marked_operation!("zlibCrc32"),
    MethodData::Plain,
)];

/// The `_closed` getter and the deprecated `bytesRead` accessor of `ZlibBase.prototype`.
fn base_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    install_members(c, prototype, &CLOSED_ACCESSOR, Attrs::ENUMERABLE, &[])?;
    // The getter and the setter each warn once, so each closes over its own `[warned]`.
    let warned = c.boolean(false);
    let getter_warned = c.array_rooted(&[warned])?;
    let setter_warned = c.array_rooted(&[warned])?;
    install_members(
        c,
        prototype,
        &BYTES_READ_ACCESSOR,
        Attrs::ENUMERABLE,
        &[getter_warned, setter_warned],
    )
}

/// The methods of `ZlibBase.prototype`, each bound to its host operation and named by the
/// empty string.
fn base_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members: Vec<Member> = [
        (
            "reset",
            crate::host::shared_vm::marked_operation!("zlibReset"),
        ),
        (
            "_flush",
            crate::host::shared_vm::marked_operation!("zlibFlushLast"),
        ),
        (
            "_final",
            crate::host::shared_vm::marked_operation!("zlibFinal"),
        ),
        (
            "flush",
            crate::host::shared_vm::marked_operation!("zlibFlush"),
        ),
        (
            "close",
            crate::host::shared_vm::marked_operation!("zlibClose"),
        ),
        (
            "_destroy",
            crate::host::shared_vm::marked_operation!("zlibDestroy"),
        ),
        (
            "_transform",
            crate::host::shared_vm::marked_operation!("zlibTransform"),
        ),
        (
            "_processChunk",
            crate::host::shared_vm::marked_operation!("zlibProcessChunk"),
        ),
    ]
    .into_iter()
    .map(|(name, operation)| {
        Member::Method(
            Method::named(name, operation, MethodData::Plain)
                .with_function_name(FunctionName::Empty),
        )
    })
    .collect();
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let shared = crate::modules::js::node_state(c);
    if let Some(module) = shared
        .borrow()
        .apis
        .builtin_cache
        .get(MODULE_CACHE)
        .copied()
    {
        return Ok(module);
    }
    for which in Internal::ALL {
        let value = which.make(c)?;
        let value = c.retain(value)?;
        shared
            .borrow_mut()
            .apis
            .builtin_cache
            .insert(which.key().to_owned(), value);
    }
    let module = build(c)?;
    let retained = c.retain(module)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(MODULE_CACHE.to_owned(), retained);
    Ok(module)
}

fn build(c: &mut Context<'_>) -> Outcome {
    let stream = crate::modules::stream_shared_vm::module(c)?;
    let transform = get(c, stream, "Transform")?;
    let base = base_class(c, transform)?;
    let zlib = abstract_class(c, "Zlib", base)?;
    let zlib_prototype = get(c, zlib, "prototype")?;
    install_members(c, zlib_prototype, &PARAMS_METHOD, Attrs::ENUMERABLE, &[])?;
    let brotli = abstract_class(c, "Brotli", zlib)?;
    let zstd = abstract_class(c, "Zstd", base)?;
    let module = c.object_rooted()?;
    install_members(c, module, &CRC32_METHOD, Attrs::ENUMERABLE, &[])?;
    let classes = public_classes(c, module, [zlib, brotli, zstd])?;
    convenience_methods(c, module, &classes)?;
    factory_methods(c, module, &classes)?;
    exported_constants(c, module)?;
    Ok(module)
}

/// The public constructors, each defined on `module` and inheriting from its family's base.
fn public_classes(
    c: &mut Context<'_>,
    module: RootId,
    [zlib, brotli, zstd]: [RootId; 3],
) -> Result<Vec<(&'static str, RootId)>, RootedError> {
    let mut classes = Vec::with_capacity(PUBLIC_CLASSES.len());
    for (name, mode) in PUBLIC_CLASSES {
        let mode_value = c.number(mode as i32 as f64);
        let data = c.array_rooted(&[mode_value])?;
        let constructor = c.host_constructor_named_with_data(
            crate::host::shared_vm::operation!("zlibConstruct"),
            name,
            data,
        )?;
        let index = c.number(1.0);
        c.set_property_rooted(data, index, constructor, data)?;
        let parent = match Family::of(mode) {
            Family::Zlib => zlib,
            Family::Brotli => brotli,
            Family::Zstd => zstd,
        };
        inherit(c, constructor, parent)?;
        let member = Member::Data(Key::Name(name), DataValue::Capture(0));
        install_members(c, module, &[member], Attrs::ENUMERABLE, &[constructor])?;
        classes.push((name, constructor));
    }
    Ok(classes)
}

/// The public class `name` among `classes`.
fn class_named(classes: &[(&str, RootId)], name: &str) -> Option<RootId> {
    classes
        .iter()
        .find(|(class, _)| *class == name)
        .map(|(_, constructor)| *constructor)
}

/// `zlib.deflate` and its synchronous siblings: each wraps its class in a one-shot function.
fn convenience_methods(
    c: &mut Context<'_>,
    module: RootId,
    classes: &[(&str, RootId)],
) -> Result<(), RootedError> {
    for (asynchronous, synchronous, class) in CONVENIENCE {
        let class = class_named(classes, class)
            .ok_or_else(|| RootedError::host("zlib convenience class missing"))?;
        let members = [
            Member::Method(
                Method::named(
                    asynchronous,
                    crate::host::shared_vm::marked_operation!("zlibAsyncWrapper"),
                    MethodData::Capture(0),
                )
                .with_function_name(FunctionName::Exact("asyncBufferWrapper")),
            ),
            Member::Method(
                Method::named(
                    synchronous,
                    crate::host::shared_vm::marked_operation!("zlibSyncWrapper"),
                    MethodData::Capture(0),
                )
                .with_function_name(FunctionName::Exact("syncBufferWrapper")),
            ),
        ];
        install_members(c, module, &members, Attrs::ENUMERABLE, &[class])?;
    }
    Ok(())
}

/// The `create*` factories, each constructing its class with the options it is given.
fn factory_methods(
    c: &mut Context<'_>,
    module: RootId,
    classes: &[(&str, RootId)],
) -> Result<(), RootedError> {
    for (name, class) in FACTORIES {
        let class = class_named(classes, class)
            .ok_or_else(|| RootedError::host("zlib factory class missing"))?;
        let factory = Member::Method(
            Method::named(
                name,
                crate::host::shared_vm::marked_operation!("zlibFactory"),
                MethodData::Capture(0),
            )
            .with_function_name(FunctionName::Exact("value")),
        );
        install_members(
            c,
            module,
            &[factory],
            Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
            &[class],
        )?;
    }
    Ok(())
}

/// `zlib.constants`, `zlib.codes`, and each constant that is not a Brotli one re-exported at the top.
fn exported_constants(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let constants = constants::constants(c)?;
    let codes = codes(c, constants)?;
    let members = [
        Member::Data(Key::Name("constants"), DataValue::Capture(0)),
        Member::Data(Key::Name("codes"), DataValue::Capture(1)),
    ];
    install_members(
        c,
        module,
        &members,
        Attrs::of(&[Attr::Enumerable]),
        &[constants, codes],
    )?;
    let mut members = Vec::new();
    let mut values = Vec::new();
    for key in c.own_keys_rooted(constants)? {
        if c.string_text(key)?
            .is_some_and(|name| name.starts_with(UNEXPORTED_CONSTANTS))
        {
            continue;
        }
        let value = c.get_property_rooted(constants, key)?;
        members.push(Member::Data(
            Key::Rooted(key),
            DataValue::Capture(values.len()),
        ));
        values.push(value);
    }
    install_members(c, module, &members, Attrs::of(&[]), &values)
}

/// `zlib.codes`: each return code by name and each name by code, frozen.
fn codes(c: &mut Context<'_>, constants: RootId) -> Outcome {
    let codes = c.object_rooted()?;
    let mut values = Vec::with_capacity(CODES.len());
    for name in CODES {
        let value = get(c, constants, name)?;
        put(c, codes, name, value)?;
        values.push((name, value));
    }
    for (name, value) in values {
        let name = c.string_rooted(name);
        c.set_property_rooted(codes, value, name, codes)?;
    }
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    call_method(c, object, "freeze", &[codes])?;
    Ok(codes)
}
