//! The `zlib` module (lib/zlib.js): compression `Transform` streams over the handles of
//! `internalBinding('zlib')`, their one-shot buffer forms, `crc32` and the constant tables.
//!
//! A stream keeps its codec state where Node keeps it: a binding handle in `_handle`, the
//! output window in `_outBuffer`/`_outOffset`, and the handle's progress (`availInBefore`,
//! `availOutBefore`, `inOff`, `flushFlag`) on the handle itself.


use crate::modules::js::{call_method, closure, get, put, Context, Outcome};
use crate::modules::stream_shared_vm::inherit;
use crate::modules::zlib_constants as constants;
use quench_runtime::{DescriptorFields, RootId, RootedError};

use super::buffers::flush_buffers;
use super::families::Family;
use super::tables::{CODES, CONVENIENCE, FACTORIES, PUBLIC_CLASSES, UNEXPORTED_CONSTANTS};

#[path = "zlib_shared_vm/families.rs"]
mod families;
#[path = "zlib_shared_vm/tables.rs"]
mod tables;
#[path = "zlib_shared_vm/validation.rs"]
mod validation;
#[path = "zlib_shared_vm/buffers.rs"]
mod buffers;
#[path = "zlib_shared_vm/construct.rs"]
mod construct;
#[path = "zlib_shared_vm/construct_zlib.rs"]
mod construct_zlib;
#[path = "zlib_shared_vm/base.rs"]
mod base;
#[path = "zlib_shared_vm/processing.rs"]
mod processing;
#[path = "zlib_shared_vm/prototype.rs"]
mod prototype;
#[path = "zlib_shared_vm/one_shot.rs"]
mod one_shot;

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
    let found = shared.borrow().builtin_cache.get(which.key()).copied();
    found.ok_or_else(|| RootedError::host("zlib module is not initialized"))
}

// ---------------------------------------------------------------------------------------
// The module
// ---------------------------------------------------------------------------------------

fn method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    function_name: &str,
) -> Result<(), RootedError> {
    let function = c.host_function_named(operation, function_name)?;
    let key = c.string_rooted(name);
    c.define_data_property_rooted(target, key, function, true, true, true)?;
    Ok(())
}

fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: RootId,
    setter: Option<RootId>,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(setter.unwrap_or_else(|| c.undefined())),
        enumerable: Some(true),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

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
    let getter = c.host_function_named(crate::host::shared_vm::operation!("zlibClosed"), "get")?;
    accessor(c, prototype, "_closed", getter, None)?;
    let warned = c.boolean(false);
    let getter = closure(
        c,
        crate::host::shared_vm::operation!("zlibBytesRead"),
        "deprecated",
        &[warned],
    )?;
    let setter = closure(
        c,
        crate::host::shared_vm::operation!("zlibSetBytesRead"),
        "deprecated",
        &[warned],
    )?;
    accessor(c, prototype, "bytesRead", getter, Some(setter))?;
    for (name, operation) in [
        ("reset", crate::host::shared_vm::operation!("zlibReset")),
        (
            "_flush",
            crate::host::shared_vm::operation!("zlibFlushLast"),
        ),
        ("_final", crate::host::shared_vm::operation!("zlibFinal")),
        ("flush", crate::host::shared_vm::operation!("zlibFlush")),
        ("close", crate::host::shared_vm::operation!("zlibClose")),
        (
            "_destroy",
            crate::host::shared_vm::operation!("zlibDestroy"),
        ),
        (
            "_transform",
            crate::host::shared_vm::operation!("zlibTransform"),
        ),
        (
            "_processChunk",
            crate::host::shared_vm::operation!("zlibProcessChunk"),
        ),
    ] {
        method(c, prototype, name, operation, "")?;
    }
    Ok(base)
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let shared = crate::modules::js::node_state(c);
    if let Some(module) = shared.borrow().builtin_cache.get(MODULE_CACHE).copied() {
        return Ok(module);
    }
    for which in Internal::ALL {
        let value = which.make(c)?;
        let value = c.retain(value)?;
        shared
            .borrow_mut()
            .builtin_cache
            .insert(which.key().to_owned(), value);
    }
    let module = build(c)?;
    let retained = c.retain(module)?;
    shared
        .borrow_mut()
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
    method(
        c,
        zlib_prototype,
        "params",
        crate::host::shared_vm::operation!("zlibParams"),
        "params",
    )?;
    let brotli = abstract_class(c, "Brotli", zlib)?;
    let zstd = abstract_class(c, "Zstd", base)?;
    let module = c.object_rooted()?;
    method(
        c,
        module,
        "crc32",
        crate::host::shared_vm::operation!("zlibCrc32"),
        "crc32",
    )?;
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
        let key = c.string_rooted(name);
        c.define_data_property_rooted(module, key, constructor, true, true, true)?;
        classes.push((name, constructor));
    }
    let class_named = |name: &str| {
        classes
            .iter()
            .find(|(class, _)| *class == name)
            .map(|(_, constructor)| *constructor)
    };
    for (asynchronous, synchronous, class) in CONVENIENCE {
        let class = class_named(class)
            .ok_or_else(|| RootedError::host("zlib convenience class missing"))?;
        for (name, operation, function_name) in [
            (
                asynchronous,
                crate::host::shared_vm::operation!("zlibAsyncWrapper"),
                "asyncBufferWrapper",
            ),
            (
                synchronous,
                crate::host::shared_vm::operation!("zlibSyncWrapper"),
                "syncBufferWrapper",
            ),
        ] {
            let function = c.host_function_named_with_data(operation, function_name, class)?;
            let key = c.string_rooted(name);
            c.define_data_property_rooted(module, key, function, true, true, true)?;
        }
    }
    for (name, class) in FACTORIES {
        let class =
            class_named(class).ok_or_else(|| RootedError::host("zlib factory class missing"))?;
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("zlibFactory"),
            "value",
            class,
        )?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(module, key, function, false, true, true)?;
    }
    let constants = constants::constants(c)?;
    let key = c.string_rooted("constants");
    c.define_data_property_rooted(module, key, constants, false, true, false)?;
    let codes = codes(c, constants)?;
    let key = c.string_rooted("codes");
    c.define_data_property_rooted(module, key, codes, false, true, false)?;
    for key in c.own_keys_rooted(constants)? {
        if c.string_text(key)?
            .is_some_and(|name| name.starts_with(UNEXPORTED_CONSTANTS))
        {
            continue;
        }
        let value = c.get_property_rooted(constants, key)?;
        c.define_data_property_rooted(module, key, value, false, false, false)?;
    }
    Ok(module)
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
