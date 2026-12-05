//! Node's `stream` family over the shared EventEmitter: the legacy `Stream`, `Readable`,
//! `Writable`, `Duplex`, `Transform` and `PassThrough`, and the end-of-stream, destroy,
//! pipeline and abort-signal utilities.
//!
//! Each stream keeps its state where Node keeps it and libraries inspect it: a
//! `_readableState`/`_writableState` object whose flags are one bit field under the
//! private `kState` symbol, projected as accessors on the state prototypes. The host keeps
//! only the fixed intrinsics (symbols, classes, scheduled operations) the module owns.

pub(crate) mod destroy;
pub(crate) mod duplex;
pub(crate) mod eos;
pub(crate) mod errors;
pub(crate) mod from;
pub(crate) mod iterator;
pub(crate) mod legacy;
pub(crate) mod pipeline;
pub(crate) mod readable;
pub(crate) mod state;
pub(crate) mod utils;
pub(crate) mod writable;

#[path = "bootstrap.rs"]
mod bootstrap;
#[path = "exports.rs"]
mod exports;
#[path = "internal.rs"]
mod internal;
#[path = "symbols.rs"]
mod symbols;
#[path = "ticks.rs"]
mod ticks;

pub(crate) use symbols::Slot;
pub(crate) use ticks::Tick;

use quench_runtime::{DescriptorFields, RootId, RootedError};

use crate::modules::js::{Context, Outcome, call_method, get, is_undefined, node_state, put};

/// The module's constructors.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Emitter,
    Stream,
    Readable,
    Writable,
    Duplex,
    Transform,
    PassThrough,
    ReadableState,
    WritableState,
    Buffer,
    DuplexSide,
}

impl Class {
    const COUNT: usize = 11;
}

/// The module's fixed roots, retained for the VM's lifetime.
#[derive(Clone, Copy)]
pub(crate) struct Intrinsics {
    slots: [RootId; Slot::ALL.len()],
    classes: [RootId; Class::COUNT],
    ticks: [RootId; Tick::ALL.len()],
    /// The `nop` callback Node's writable compares callbacks with.
    pub(crate) nop: RootId,
    /// `Promise` and `Promise.prototype.then` as the module found them: `await` looks
    /// neither up.
    promise: RootId,
    promise_then: RootId,
    pub(crate) module: RootId,
}

crate::host::startup_snapshot::host_snap_struct!(Intrinsics {
    slots,
    classes,
    ticks,
    nop,
    promise,
    promise_then,
    module
});

impl Intrinsics {
    pub(crate) fn slot(&self, slot: Slot) -> RootId {
        self.slots[slot as usize]
    }
    pub(crate) fn class(&self, class: Class) -> RootId {
        self.classes[class as usize]
    }
    fn tick(&self, tick: Tick) -> RootId {
        self.ticks[tick as usize]
    }
}

// The intrinsic arrays are indexed by discriminant: each `ALL` lists its enum in order.
const _: () = {
    let mut index = 0;
    while index < Slot::ALL.len() {
        assert!(Slot::ALL[index] as usize == index);
        index += 1;
    }
    let mut index = 0;
    while index < Tick::ALL.len() {
        assert!(Tick::ALL[index] as usize == index);
        index += 1;
    }
};

/// What `pick` reads of the intrinsics, without copying the rest.
pub(crate) fn intrinsic<T>(
    c: &mut Context<'_>,
    pick: impl FnOnce(&Intrinsics) -> T,
) -> Result<T, RootedError> {
    let picked = node_state(c).borrow().stream_intrinsics.as_ref().map(pick);
    picked.ok_or_else(|| RootedError::host("stream module is not initialized"))
}

/// Makes `constructor` and its prototype inherit from `parent` and its prototype, as
/// `class extends` does; returns the prototype.
pub(crate) fn inherit(c: &mut Context<'_>, constructor: RootId, parent: RootId) -> Outcome {
    let prototype = get(c, constructor, "prototype")?;
    let parent_prototype = get(c, parent, "prototype")?;
    c.set_prototype_rooted(prototype, parent_prototype)?;
    c.set_prototype_rooted(constructor, parent)?;
    Ok(prototype)
}

impl crate::modules::js::SlotKey for Slot {
    #[inline]
    fn key(self, c: &mut Context<'_>) -> Outcome {
        intrinsic(c, |i| i.slot(self))
    }
}

pub(crate) use crate::modules::js::{get_slot, put_slot};

/// Whether `object[name]` is truthy.
pub(crate) fn truthy_member(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.truthy_rooted(value)
}

/// The number a numeric field holds, read as JavaScript arithmetic reads it.
pub(crate) fn number(c: &mut Context<'_>, object: RootId, name: &str) -> Result<f64, RootedError> {
    let value = get(c, object, name)?;
    match c.rooted_value(value).and_then(|value| value.as_number()) {
        Some(number) => Ok(number),
        None => c.to_number(value),
    }
}

pub(crate) fn put_number(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: f64,
) -> Result<(), RootedError> {
    let value = c.number(value);
    put(c, object, name, value)
}

pub(crate) fn put_bool(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: bool,
) -> Result<(), RootedError> {
    let value = c.boolean(value);
    put(c, object, name, value)
}

/// `stream.emit(event, ...args)`, through the stream's own `emit`.
pub(crate) fn emit(
    c: &mut Context<'_>,
    stream: RootId,
    event: &str,
    args: &[RootId],
) -> Result<bool, RootedError> {
    let event = c.string_rooted(event);
    emit_key(c, stream, event, args)
}

pub(crate) fn emit_key(
    c: &mut Context<'_>,
    stream: RootId,
    event: RootId,
    args: &[RootId],
) -> Result<bool, RootedError> {
    let mut values = Vec::with_capacity(args.len() + 1);
    values.push(event);
    values.extend_from_slice(args);
    let result = call_method(c, stream, "emit", &values)?;
    c.truthy_rooted(result)
}

pub(crate) fn listener_count(
    c: &mut Context<'_>,
    emitter: RootId,
    event: &str,
) -> Result<f64, RootedError> {
    let event = c.string_rooted(event);
    let count = call_method(c, emitter, "listenerCount", &[event])?;
    c.to_number(count)
}

pub(crate) fn on(
    c: &mut Context<'_>,
    emitter: RootId,
    event: &str,
    listener: RootId,
) -> Result<(), RootedError> {
    let event = c.string_rooted(event);
    call_method(c, emitter, "on", &[event, listener]).map(drop)
}

pub(crate) fn once(
    c: &mut Context<'_>,
    emitter: RootId,
    event: &str,
    listener: RootId,
) -> Result<(), RootedError> {
    let event = c.string_rooted(event);
    call_method(c, emitter, "once", &[event, listener]).map(drop)
}

pub(crate) fn remove_listener(
    c: &mut Context<'_>,
    emitter: RootId,
    event: &str,
    listener: RootId,
) -> Result<(), RootedError> {
    let event = c.string_rooted(event);
    call_method(c, emitter, "removeListener", &[event, listener]).map(drop)
}

/// `process.nextTick(operation, ...args)` for one of the module's scheduled operations.
pub(crate) fn tick(
    c: &mut Context<'_>,
    operation: Tick,
    args: &[RootId],
) -> Result<(), RootedError> {
    let callback = intrinsic(c, |i| i.tick(operation))?;
    next_tick(c, callback, args)
}

/// `process.nextTick(callback, ...args)`.
pub(crate) fn next_tick(
    c: &mut Context<'_>,
    callback: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let receiver = c.undefined();
    super::shared_event_loop::queue_next_tick(c, callback, receiver, args)
}

/// A call's completion as JavaScript's `try`/`catch` sees it: its value, or the value it
/// threw. A host failure that threw no value still propagates.
pub(crate) fn attempt<T>(result: Result<T, RootedError>) -> Result<Result<T, RootId>, RootedError> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(RootedError {
            exception: Some(exception),
            ..
        }) => Ok(Err(exception)),
        Err(error) => Err(error),
    }
}

/// `await value`, continuing with `fulfilled(result)` or `rejected(reason)` as reactions.
pub(crate) fn await_then(
    c: &mut Context<'_>,
    value: RootId,
    fulfilled: RootId,
    rejected: RootId,
) -> Result<(), RootedError> {
    let intrinsics = intrinsic(c, |i| *i)?;
    let promise = if promise_resolves_to_itself(c, value, intrinsics.promise)? {
        value
    } else {
        let promise = c.pending_promise_rooted()?;
        c.resolve_promise_rooted(promise, value)?;
        promise
    };
    c.call_rooted(intrinsics.promise_then, promise, &[fulfilled, rejected])?;
    Ok(())
}

/// `PromiseResolve(%Promise%, value)` returns `value` itself: a promise of `%Promise%`.
fn promise_resolves_to_itself(
    c: &mut Context<'_>,
    value: RootId,
    constructor: RootId,
) -> Result<bool, RootedError> {
    if !c.is_promise_rooted(value)? {
        return Ok(false);
    }
    let own = get(c, value, "constructor")?;
    c.strict_equal_rooted(own, constructor)
}

/// An iterator result `{ value, done }`.
pub(crate) fn iterator_result(c: &mut Context<'_>, value: RootId, done: bool) -> Outcome {
    let result = c.object_rooted()?;
    put(c, result, "value", value)?;
    put_bool(c, result, "done", done)?;
    Ok(result)
}

/// A key a class member is installed under.
#[derive(Clone, Copy)]
pub(crate) enum Key {
    Name(&'static str),
    Symbol(Slot),
}

fn key_root(c: &mut Context<'_>, key: Key) -> Outcome {
    Ok(match key {
        Key::Name(name) => c.string_rooted(name),
        Key::Symbol(slot) => intrinsic(c, |i| i.slot(slot))?,
    })
}

/// Methods as Node assigns them: enumerable, writable and configurable.
/// Each is `(key, operation, function name)`.
pub(crate) fn define_methods(
    c: &mut Context<'_>,
    target: RootId,
    methods: &[(Key, crate::host::shared_vm::MarkedOperation, &str)],
) -> Result<(), RootedError> {
    for &(key, operation, name) in methods {
        let function = c.host_function_named(operation.id(), name)?;
        let key = key_root(c, key)?;
        c.define_data_property_rooted(target, key, function, true, true, true)?;
    }
    Ok(())
}

/// An accessor pair as `Object.defineProperties` installs it without `enumerable`.
pub(crate) fn define_accessor(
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
        enumerable: Some(false),
        configurable: Some(false),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

/// The `stream` module, built on first use with the classes and utilities it exports.
/// The symbols and scheduled operations are published first: the classes' members are keyed
/// by them.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    if let Some(intrinsics) = node_state(c).borrow().stream_intrinsics {
        if !is_undefined(c, intrinsics.module) {
            return Ok(intrinsics.module);
        }
    }
    let built = bootstrap::build(c);
    if built.is_err() {
        node_state(c).borrow_mut().stream_intrinsics = None;
    }
    built
}

/// `stream/promises`, the object `stream.promises` returns.
pub(crate) fn promises(c: &mut Context<'_>) -> Outcome {
    let stream = module(c)?;
    get(c, stream, "promises")
}

/// A getter returning the value it closes over.
pub(crate) fn constant(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    c.host_function_data()
}

pub(crate) fn nop(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Ok(c.undefined())
}

/// Node's `internal/streams/*` modules (under `--expose-internals`), as the exports those
/// modules have.
pub(crate) fn internal_streams_module(c: &mut Context<'_>, name: &str) -> Outcome {
    let stream = module(c)?;
    match name {
        "internal/streams/readable" => get(c, stream, "Readable"),
        "internal/streams/writable" => get(c, stream, "Writable"),
        "internal/streams/duplex" => get(c, stream, "Duplex"),
        "internal/streams/transform" => get(c, stream, "Transform"),
        "internal/streams/passthrough" => get(c, stream, "PassThrough"),
        "internal/streams/end-of-stream" => get(c, stream, "finished"),
        _ => internal::internal_module(c, name),
    }
}
