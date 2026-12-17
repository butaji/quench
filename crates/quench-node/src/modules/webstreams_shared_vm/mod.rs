//! The WHATWG Streams standard as Node exposes it (`stream/web` and the stream globals):
//! readable, writable and transform streams with their readers, writers and controllers,
//! the queuing strategies, and the encoding and compression transforms.
//!
//! Every instance keeps its internal slots in one null-prototype record under a private
//! symbol; the record's `brand` names the interface it implements, which is the brand check.
//! Algorithms follow Node's `lib/internal/webstreams`, including where its promise and
//! microtask steps differ from the standard's prose, so reactions run in Node's order.

pub(crate) mod adapters;
pub(crate) mod byte;
pub(crate) mod codecs;
pub(crate) mod pipe;
pub(crate) mod readable;
mod states;
pub(crate) mod strategies;
pub(crate) mod transform;
pub(crate) mod writable;

#[path = "buffers.rs"]
mod buffers;
#[path = "class_build.rs"]
mod class_build;
#[path = "errors.rs"]
mod errors;
/// A queue of values: a record heading a singly linked list of `{ value, next }` cells.
#[path = "list.rs"]
pub(crate) mod list;
#[path = "promises.rs"]
mod promises;
#[path = "queue_sizes.rs"]
mod queue_sizes;
#[path = "validation.rs"]
mod validation;

use crate::host::shared_vm::operation;
use crate::modules::host_members::{define_data, define_value};
pub(crate) use buffers::*;
pub(crate) use class_build::*;
pub(crate) use errors::*;
pub(crate) use promises::*;
pub(crate) use validation::*;

use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::js::{
    arg, fail, get, is_nullish, is_pending, is_undefined, put, rejected, resolved,
    resolved_undefined, settle, settle_undefined, Context, Done, Outcome,
};
use crate::{
    modules::host_members::{self, Members},
    modules::js::memo,
};
use quench_runtime::{RootId, RootedError};

/// The `builtin_cache` key of the realm's streams intrinsics.
const INTRINSICS: &str = "\0webstreams:intrinsics";

/// The interfaces the module implements, by the brand their records carry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Brand {
    ReadableStream,
    DefaultReader,
    ByobReader,
    ByobRequest,
    DefaultController,
    ByteController,
    WritableStream,
    Writer,
    WritableController,
    TransformStream,
    TransformController,
    ByteLengthStrategy,
    CountStrategy,
    TextEncoderStream,
    TextDecoderStream,
    CompressionStream,
    DecompressionStream,
}

impl Brand {
    /// Indexed by discriminant, in declaration order.
    const NAMES: [&'static str; 17] = [
        "ReadableStream",
        "ReadableStreamDefaultReader",
        "ReadableStreamBYOBReader",
        "ReadableStreamBYOBRequest",
        "ReadableStreamDefaultController",
        "ReadableByteStreamController",
        "WritableStream",
        "WritableStreamDefaultWriter",
        "WritableStreamDefaultController",
        "TransformStream",
        "TransformStreamDefaultController",
        "ByteLengthQueuingStrategy",
        "CountQueuingStrategy",
        "TextEncoderStream",
        "TextDecoderStream",
        "CompressionStream",
        "DecompressionStream",
    ];
    const ALL: [Self; 17] = [
        Self::ReadableStream,
        Self::DefaultReader,
        Self::ByobReader,
        Self::ByobRequest,
        Self::DefaultController,
        Self::ByteController,
        Self::WritableStream,
        Self::Writer,
        Self::WritableController,
        Self::TransformStream,
        Self::TransformController,
        Self::ByteLengthStrategy,
        Self::CountStrategy,
        Self::TextEncoderStream,
        Self::TextDecoderStream,
        Self::CompressionStream,
        Self::DecompressionStream,
    ];

    /// The interface's name: its class's, its `Symbol.toStringTag`'s and its export's.
    pub(crate) const fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    fn index(self) -> f64 {
        self as usize as f64
    }
}

/// `stream/web`'s exports, in Node's order.
const EXPORTS: [Brand; 17] = [
    Brand::ReadableStream,
    Brand::DefaultReader,
    Brand::ByobReader,
    Brand::ByobRequest,
    Brand::ByteController,
    Brand::DefaultController,
    Brand::TransformStream,
    Brand::TransformController,
    Brand::WritableStream,
    Brand::Writer,
    Brand::WritableController,
    Brand::ByteLengthStrategy,
    Brand::CountStrategy,
    Brand::TextEncoderStream,
    Brand::TextDecoderStream,
    Brand::CompressionStream,
    Brand::DecompressionStream,
];

/// The intrinsics record's members.
pub(crate) mod key {
    pub(crate) use crate::modules::keys::STATE;
    pub(crate) const THEN: &str = "then";
    pub(crate) const IS_CLOSED: &str = "isClosedPromise";
    pub(crate) const ERROR_FUNCTION: &str = "controllerErrorFunction";
    pub(crate) use crate::modules::keys::INSPECT;
    pub(crate) const ASYNC_ITERATOR: &str = "AsyncIterator";
    pub(crate) const ASYNC_ITERATOR_KEY: &str = "asyncIterator";
    pub(crate) const TO_STRING_TAG: &str = "toStringTag";
    pub(crate) const TRANSFER: &str = "transfer";
    pub(crate) const SLICE: &str = "slice";
    pub(crate) const UINT8_ARRAY: &str = "Uint8Array";
    pub(crate) const DATA_VIEW: &str = "DataView";
    pub(crate) const ARRAY_BUFFER: &str = "ArrayBuffer";
    pub(crate) const BUFFER: &str = "Buffer";
    pub(crate) const MODULE: &str = "module";
    /// Node's `kCloseSentinel`, made on first use.
    pub(crate) const CLOSE_SENTINEL: &str = "closeSentinel";
    /// The shared errors a released reader or writer reports, made on first use.
    pub(crate) const READER_RELEASED: &str = "readerReleased";
    pub(crate) const READER_RELEASING: &str = "readerReleasing";
    pub(crate) const WRITER_RELEASED: &str = "writerReleased";
    /// `nodejs.stream.*` protocol symbols the stream utilities read.
    pub(crate) const IS_DISTURBED: &str = "isDisturbed";
    pub(crate) const IS_ERRORED: &str = "isErrored";
    pub(crate) const IS_READABLE: &str = "isReadable";
    pub(crate) const IS_WRITABLE: &str = "isWritable";
}

/// Registered symbols the module keys protocol members with.
const REGISTERED_SYMBOLS: [(&str, &str); 7] = [
    (key::IS_CLOSED, "nodejs.webstream.isClosedPromise"),
    (
        key::ERROR_FUNCTION,
        "nodejs.webstream.controllerErrorFunction",
    ),
    (key::INSPECT, "nodejs.util.inspect.custom"),
    (key::IS_DISTURBED, "nodejs.stream.disturbed"),
    (key::IS_ERRORED, "nodejs.stream.errored"),
    (key::IS_READABLE, "nodejs.stream.readable"),
    (key::IS_WRITABLE, "nodejs.stream.writable"),
];

/// Every record's brand field.
pub(crate) const BRAND: &str = "brand";

// ---- Values and records

pub(crate) fn flag(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.truthy_rooted(value)
}

pub(crate) fn put_flag(c: &mut Context<'_>, object: RootId, name: &str, value: bool) -> Done {
    let value = c.boolean(value);
    put(c, object, name, value)
}

pub(crate) fn num(c: &mut Context<'_>, object: RootId, name: &str) -> Result<f64, RootedError> {
    let value = get(c, object, name)?;
    Ok(c.rooted_value(value)
        .and_then(|value| value.as_number())
        .unwrap_or(f64::NAN))
}

pub(crate) fn put_num(c: &mut Context<'_>, object: RootId, name: &str, value: f64) -> Done {
    let value = c.number(value);
    put(c, object, name, value)
}

pub(crate) fn same(c: &mut Context<'_>, left: RootId, right: RootId) -> Result<bool, RootedError> {
    c.strict_equal_rooted(left, right)
}

/// A fresh null-prototype record of `names` holding `values`, made at its final shape.
pub(crate) fn record(
    c: &mut Context<'_>,
    names: &'static [&'static str],
    values: &[RootId],
) -> Outcome {
    c.record_rooted(true, names, values)
}

/// A plain object of `names` holding `values` in order, as an object literal makes it.
pub(crate) fn literal(
    c: &mut Context<'_>,
    names: &'static [&'static str],
    values: &[RootId],
) -> Outcome {
    c.record_rooted(false, names, values)
}

/// `{ value, done }`, in the order Node's read requests write it.
pub(crate) fn read_result(c: &mut Context<'_>, value: RootId, done: bool) -> Outcome {
    let done = c.boolean(done);
    literal(c, &["value", "done"], &[value, done])
}

/// `{ done, value }`, in the order Node's async iterator writes a finished step.
pub(crate) fn done_result(c: &mut Context<'_>, value: RootId) -> Outcome {
    let done = c.boolean(true);
    literal(c, &["done", "value"], &[done, value])
}

// ---- Intrinsics

/// The realm's intrinsics record, built on first use from the startup intrinsics.
pub(crate) fn intrinsics(c: &mut Context<'_>) -> Outcome {
    memo(c, INTRINSICS, |c| {
        c.with_startup_intrinsics(build_intrinsics)
    })
}

pub(crate) fn intrinsic(c: &mut Context<'_>, name: &str) -> Outcome {
    let intrinsics = intrinsics(c)?;
    get(c, intrinsics, name)
}

/// The `[kControllerErrorFunction]` a stream keeps: its controller's `error`, or a no-op.
pub(crate) fn set_error_function(c: &mut Context<'_>, object: RootId, function: RootId) -> Done {
    let key = intrinsic(c, key::ERROR_FUNCTION)?;
    define_data(
        c,
        object,
        &[(Key::Rooted(key), function)],
        Attrs::ENUMERABLE,
    )?;
    Ok(())
}

/// `stream[kIsClosedPromise]`, which the stream utilities' `finished` reads.
pub(crate) fn expose_closed_promise(c: &mut Context<'_>, object: RootId, closed: RootId) -> Done {
    let holder = literal(c, &[crate::modules::keys::PROMISE], &[closed])?;
    let key = intrinsic(c, key::IS_CLOSED)?;
    define_data(c, object, &[(Key::Rooted(key), holder)], Attrs::ENUMERABLE)?;
    Ok(())
}

/// Whether `object[name]` holds a value rather than `undefined`.
pub(crate) fn present(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    Ok(!is_undefined(c, value))
}

/// Sets `object[name]` to `undefined`.
pub(crate) fn clear(c: &mut Context<'_>, object: RootId, name: &str) -> Done {
    let undefined = c.undefined();
    put(c, object, name, undefined)
}

fn build_intrinsics(c: &mut Context<'_>) -> Outcome {
    let state = c.private_symbol_rooted(Some("kState"));
    let table = record(c, &[key::STATE], &[state])?;
    let global = c.global_root()?;
    let promise = get(c, global, "Promise")?;
    let promise_prototype = get(c, promise, "prototype")?;
    let then = get(c, promise_prototype, "then")?;
    put(c, table, key::THEN, then)?;
    copy_symbols(c, table, global)?;
    copy_globals(c, table, global)?;
    let async_iterator = build_async_iterator(c)?;
    put(c, table, key::ASYNC_ITERATOR, async_iterator)?;
    Ok(table)
}

/// The registered protocol symbols and the well-known symbols the intrinsics name.
fn copy_symbols(c: &mut Context<'_>, table: RootId, global: RootId) -> Done {
    let symbol = get(c, global, "Symbol")?;
    let registry = get(c, symbol, "for")?;
    for (member, key) in REGISTERED_SYMBOLS {
        let key = c.string_rooted(key);
        let value = c.call_rooted(registry, symbol, &[key])?;
        put(c, table, member, value)?;
    }
    for member in [key::ASYNC_ITERATOR_KEY, key::TO_STRING_TAG] {
        let value = get(c, symbol, member)?;
        put(c, table, member, value)?;
    }
    Ok(())
}

/// The global constructors and the ArrayBuffer and Buffer members the buffers use.
fn copy_globals(c: &mut Context<'_>, table: RootId, global: RootId) -> Done {
    for name in [key::UINT8_ARRAY, key::DATA_VIEW, key::ARRAY_BUFFER] {
        let value = get(c, global, name)?;
        put(c, table, name, value)?;
    }
    let array_buffer = get(c, global, key::ARRAY_BUFFER)?;
    let array_buffer_prototype = get(c, array_buffer, "prototype")?;
    for name in [key::TRANSFER, key::SLICE] {
        let value = get(c, array_buffer_prototype, name)?;
        put(c, table, name, value)?;
    }
    // A lazy global read by name: its getter is linked with this read.
    let _ = operation!("bufferGlobalGet");
    let buffer = get(c, global, key::BUFFER)?;
    put(c, table, key::BUFFER, buffer)
}

/// Node's `AsyncIterator`: `{ __proto__: AsyncIteratorPrototype, next, return }`.
fn build_async_iterator(c: &mut Context<'_>) -> Outcome {
    let async_iterator = c.object_rooted()?;
    let prototype = c.async_iterator_prototype_rooted();
    c.set_prototype_rooted(async_iterator, prototype)?;
    let undefined = c.undefined();
    for name in ["next", "return"] {
        define_value(c, async_iterator, name, undefined, Attrs::ENUMERABLE)?;
    }
    Ok(async_iterator)
}

// ---- Branded instances

/// A new instance of `brand`'s class carrying `state`, whose `brand` this sets.
pub(crate) fn instance(c: &mut Context<'_>, brand: Brand, state: RootId) -> Outcome {
    let prototype = prototype(c, brand)?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    attach(c, object, brand, state)?;
    Ok(object)
}

/// Gives `object` the internal slots `state` as an instance of `brand`.
pub(crate) fn attach(c: &mut Context<'_>, object: RootId, brand: Brand, state: RootId) -> Done {
    let brand = c.number(brand.index());
    put(c, state, BRAND, brand)?;
    let key = intrinsic(c, key::STATE)?;
    define_data(c, object, &[(Key::Rooted(key), state)], Attrs::HIDDEN)?;
    Ok(())
}

/// The internal slots of `value` when it is an instance of `brand`.
pub(crate) fn state_of(
    c: &mut Context<'_>,
    value: RootId,
    brand: Brand,
) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(None);
    }
    let key = intrinsic(c, key::STATE)?;
    if c.own_property_fields_rooted(value, key)?.is_none() {
        return Ok(None);
    }
    let state = c.get_property_rooted(value, key)?;
    Ok((num(c, state, BRAND)? == brand.index()).then_some(state))
}

pub(crate) fn is(c: &mut Context<'_>, value: RootId, brand: Brand) -> Result<bool, RootedError> {
    Ok(state_of(c, value, brand)?.is_some())
}

/// The internal slots of a receiver that must be an instance of `brand`.
pub(crate) fn this_state(c: &mut Context<'_>, this: RootId, brand: Brand) -> Outcome {
    match state_of(c, this, brand)? {
        Some(state) => Ok(state),
        None => Err(throw(c, WebError::InvalidThis(brand.name()))),
    }
}

/// The internal slots of an object the module made as an instance of `brand`.
pub(crate) fn slots(c: &mut Context<'_>, object: RootId) -> Outcome {
    let key = intrinsic(c, key::STATE)?;
    c.get_property_rooted(object, key)
}

fn prototype(c: &mut Context<'_>, brand: Brand) -> Outcome {
    let classes = classes(c)?;
    let class = get(c, classes, brand.name())?;
    get(c, class, "prototype")
}

pub(crate) use crate::modules::stream_shared_vm::attempt;

/// The module's classes, by interface name, built once.
pub(crate) fn classes(c: &mut Context<'_>) -> Outcome {
    let intrinsics = intrinsics(c)?;
    let built = get(c, intrinsics, key::MODULE)?;
    if !is_undefined(c, built) {
        return Ok(built);
    }
    let table = c.null_object_rooted()?;
    put(c, intrinsics, key::MODULE, table)?;
    let built = c.with_startup_intrinsics(|c| {
        readable::build(c, table)?;
        byte::build(c, table)?;
        writable::build(c, table)?;
        transform::build(c, table)?;
        strategies::build(c, table)?;
        codecs::build(c, table)
    });
    if built.is_err() {
        let undefined = c.undefined();
        put(c, intrinsics, key::MODULE, undefined)?;
    }
    built?;
    Ok(table)
}

/// The `stream/web` module.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let classes = classes(c)?;
    let module = c.object_rooted()?;
    for brand in EXPORTS {
        let class = get(c, classes, brand.name())?;
        define_value(c, module, brand.name(), class, Attrs::ENUMERABLE)?;
    }
    Ok(module)
}

/// The stream globals' lazy initializer: each global is its class.
pub(crate) fn initialize_globals(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let classes = classes(c)?;
    let global = c.global_root()?;
    for brand in Brand::ALL {
        let class = get(c, classes, brand.name())?;
        define_value(c, global, brand.name(), class, Attrs::HIDDEN)?;
    }
    Ok(c.undefined())
}

/// The globals `initialize_globals` defines.
pub(crate) const GLOBALS: [&str; 17] = {
    let mut names = [""; Brand::ALL.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = EXPORTS[index].name();
        index += 1;
    }
    names
};

// The brand records index `Brand::ALL` by discriminant.
const _: () = {
    let mut index = 0;
    while index < Brand::ALL.len() {
        assert!(Brand::ALL[index] as usize == index);
        index += 1;
    }
};
