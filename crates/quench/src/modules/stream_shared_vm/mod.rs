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

use quench_runtime::{DescriptorFields, RootId, RootedError};

use crate::modules::js::{Context, Outcome, call_method, get, is_undefined, node_state, put};

/// The symbols the stream classes key their private and protocol slots with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    State,
    ErroredValue,
    DefaultEncodingValue,
    DecoderValue,
    EncodingValue,
    OnFinishedValue,
    WriteCbValue,
    AfterWriteTickInfoValue,
    BufferedValue,
    OnConstructed,
    Destroy,
    Construct,
    Callback,
    PairCallback,
    OtherSide,
    IsDestroyed,
    IsErrored,
    IsReadable,
    IsWritable,
    IsDisturbed,
    Rejection,
    AsyncDispose,
    AsyncIterator,
    Iterator,
    HasInstance,
    Dispose,
}

/// Where a slot's symbol comes from.
enum SymbolSource {
    /// A fresh `Symbol(description)`, private to the module.
    Private(&'static str),
    /// A private name no reflection exposes (a class's `#field`).
    PrivateName(&'static str),
    /// `Symbol.for(key)`, shared with every library that names it.
    Registered(&'static str),
    /// A well-known `Symbol[name]`.
    WellKnown(&'static str),
    /// A well-known `Symbol[name]`, or `Symbol.for(key)` where the engine lacks it.
    WellKnownOr(&'static str, &'static str),
}

impl Slot {
    const ALL: [Self; 26] = [
        Self::State,
        Self::ErroredValue,
        Self::DefaultEncodingValue,
        Self::DecoderValue,
        Self::EncodingValue,
        Self::OnFinishedValue,
        Self::WriteCbValue,
        Self::AfterWriteTickInfoValue,
        Self::BufferedValue,
        Self::OnConstructed,
        Self::Destroy,
        Self::Construct,
        Self::Callback,
        Self::PairCallback,
        Self::OtherSide,
        Self::IsDestroyed,
        Self::IsErrored,
        Self::IsReadable,
        Self::IsWritable,
        Self::IsDisturbed,
        Self::Rejection,
        Self::AsyncDispose,
        Self::AsyncIterator,
        Self::Iterator,
        Self::HasInstance,
        Self::Dispose,
    ];

    fn source(self) -> SymbolSource {
        use SymbolSource::*;
        match self {
            Self::State => Private("kState"),
            Self::ErroredValue => Private("kErroredValue"),
            Self::DefaultEncodingValue => Private("kDefaultEncodingValue"),
            Self::DecoderValue => Private("kDecoderValue"),
            Self::EncodingValue => Private("kEncodingValue"),
            Self::OnFinishedValue => Private("kOnFinishedValue"),
            Self::WriteCbValue => Private("kWriteCbValue"),
            Self::AfterWriteTickInfoValue => Private("kAfterWriteTickInfoValue"),
            Self::BufferedValue => Private("kBufferedValue"),
            Self::OnConstructed => Private("kOnConstructed"),
            Self::Destroy => Private("kDestroy"),
            Self::Construct => Private("kConstruct"),
            Self::Callback => Private("kCallback"),
            Self::PairCallback => Private("Callback"),
            Self::OtherSide => PrivateName("#otherSide"),
            Self::IsDestroyed => Registered("nodejs.stream.destroyed"),
            Self::IsErrored => Registered("nodejs.stream.errored"),
            Self::IsReadable => Registered("nodejs.stream.readable"),
            Self::IsWritable => Registered("nodejs.stream.writable"),
            Self::IsDisturbed => Registered("nodejs.stream.disturbed"),
            Self::Rejection => Registered("nodejs.rejection"),
            Self::AsyncDispose => WellKnownOr("asyncDispose", "nodejs.asyncDispose"),
            Self::AsyncIterator => WellKnown("asyncIterator"),
            Self::Iterator => WellKnown("iterator"),
            Self::HasInstance => WellKnown("hasInstance"),
            Self::Dispose => WellKnownOr("dispose", "nodejs.dispose"),
        }
    }
}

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

/// Operations a stream schedules with `process.nextTick`, each a host function made once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tick {
    EmitReadable,
    MaybeReadMore,
    ReadZero,
    UpdateReadableListening,
    Resume,
    EndReadable,
    EndWritable,
    OnWriteError,
    AfterWrite,
    AfterWriteBatch,
    FinishIfNeeded,
    Finish,
    ErrorBuffer,
    EmitErrorClose,
    EmitClose,
    EmitError,
    Construct,
    EmitCloseLegacy,
    EmitErrorCloseLegacy,
}

impl Tick {
    const ALL: [Self; 19] = [
        Self::EmitReadable,
        Self::MaybeReadMore,
        Self::ReadZero,
        Self::UpdateReadableListening,
        Self::Resume,
        Self::EndReadable,
        Self::EndWritable,
        Self::OnWriteError,
        Self::AfterWrite,
        Self::AfterWriteBatch,
        Self::FinishIfNeeded,
        Self::Finish,
        Self::ErrorBuffer,
        Self::EmitErrorClose,
        Self::EmitClose,
        Self::EmitError,
        Self::Construct,
        Self::EmitCloseLegacy,
        Self::EmitErrorCloseLegacy,
    ];

    /// The host operation, and the name of the Node function it is.
    fn operation(self) -> (crate::host::shared_vm::MarkedOperation, &'static str) {
        match self {
            Self::EmitReadable => (
                crate::host::shared_vm::marked_operation!("streamTickEmitReadable"),
                "emitReadable_",
            ),
            Self::MaybeReadMore => (
                crate::host::shared_vm::marked_operation!("streamTickMaybeReadMore"),
                "maybeReadMore_",
            ),
            Self::ReadZero => (
                crate::host::shared_vm::marked_operation!("streamTickReadZero"),
                "nReadingNextTick",
            ),
            Self::UpdateReadableListening => (
                crate::host::shared_vm::marked_operation!("streamTickUpdateReadableListening"),
                "updateReadableListening",
            ),
            Self::Resume => (
                crate::host::shared_vm::marked_operation!("streamTickResume"),
                "resume_",
            ),
            Self::EndReadable => (
                crate::host::shared_vm::marked_operation!("streamTickEndReadable"),
                "endReadableNT",
            ),
            Self::EndWritable => (
                crate::host::shared_vm::marked_operation!("streamTickEndWritable"),
                "endWritableNT",
            ),
            Self::OnWriteError => (
                crate::host::shared_vm::marked_operation!("streamTickOnWriteError"),
                "onwriteError",
            ),
            Self::AfterWrite => (
                crate::host::shared_vm::marked_operation!("streamTickAfterWrite"),
                "afterWrite",
            ),
            Self::AfterWriteBatch => (
                crate::host::shared_vm::marked_operation!("streamTickAfterWriteTick"),
                "afterWriteTick",
            ),
            Self::FinishIfNeeded => (
                crate::host::shared_vm::marked_operation!("streamTickFinishIfNeeded"),
                "",
            ),
            Self::Finish => (
                crate::host::shared_vm::marked_operation!("streamTickFinish"),
                "finish",
            ),
            Self::ErrorBuffer => (
                crate::host::shared_vm::marked_operation!("streamTickErrorBuffer"),
                "errorBuffer",
            ),
            Self::EmitErrorClose => (
                crate::host::shared_vm::marked_operation!("streamTickEmitErrorClose"),
                "emitErrorCloseNT",
            ),
            Self::EmitClose => (
                crate::host::shared_vm::marked_operation!("streamTickEmitClose"),
                "emitCloseNT",
            ),
            Self::EmitError => (
                crate::host::shared_vm::marked_operation!("streamTickEmitError"),
                "emitErrorNT",
            ),
            Self::Construct => (
                crate::host::shared_vm::marked_operation!("streamTickConstruct"),
                "constructNT",
            ),
            Self::EmitCloseLegacy => (
                crate::host::shared_vm::marked_operation!("streamTickEmitCloseLegacy"),
                "emitCloseLegacy",
            ),
            Self::EmitErrorCloseLegacy => (
                crate::host::shared_vm::marked_operation!("streamTickEmitErrorCloseLegacy"),
                "emitErrorCloseLegacy",
            ),
        }
    }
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

pub(crate) fn get_slot(c: &mut Context<'_>, object: RootId, slot: Slot) -> Outcome {
    let key = intrinsic(c, |i| i.slot(slot))?;
    c.get_property_rooted(object, key)
}

pub(crate) fn put_slot(
    c: &mut Context<'_>,
    object: RootId,
    slot: Slot,
    value: RootId,
) -> Result<(), RootedError> {
    let key = intrinsic(c, |i| i.slot(slot))?;
    c.set_property_rooted(object, key, value, object).map(drop)
}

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

fn make_symbol(c: &mut Context<'_>, source: SymbolSource) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let registered = |c: &mut Context<'_>, key: &str| {
        let description = c.string_rooted(key);
        call_method(c, symbol, "for", &[description])
    };
    match source {
        SymbolSource::Private(description) => Ok(c.symbol_rooted(Some(description))),
        SymbolSource::PrivateName(description) => Ok(c.private_symbol_rooted(Some(description))),
        SymbolSource::Registered(key) => registered(c, key),
        SymbolSource::WellKnown(name) => get(c, symbol, name),
        SymbolSource::WellKnownOr(name, key) => {
            let known = get(c, symbol, name)?;
            if is_undefined(c, known) {
                registered(c, key)
            } else {
                Ok(known)
            }
        }
    }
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
    let built = build(c);
    if built.is_err() {
        node_state(c).borrow_mut().stream_intrinsics = None;
    }
    built
}

fn build(c: &mut Context<'_>) -> Outcome {
    let undefined = c.undefined();
    let mut slots = [undefined; Slot::ALL.len()];
    for (index, slot) in Slot::ALL.iter().enumerate() {
        let symbol = make_symbol(c, slot.source())?;
        slots[index] = c.retain(symbol)?;
    }
    let mut ticks = [undefined; Tick::ALL.len()];
    for (index, tick) in Tick::ALL.iter().enumerate() {
        let (operation, name) = tick.operation();
        let function = c.host_function_named(operation.id(), name)?;
        ticks[index] = c.retain(function)?;
    }
    let nop = c.host_function_named(crate::host::shared_vm::operation!("streamNop"), "nop")?;
    let nop = c.retain(nop)?;
    let global = c.global_root()?;
    let promise = get(c, global, "Promise")?;
    let promise_prototype = get(c, promise, "prototype")?;
    let promise_then = get(c, promise_prototype, "then")?;
    let promise_then = c.retain(promise_then)?;
    let promise = c.retain(promise)?;
    let mut intrinsics = Intrinsics {
        slots,
        classes: [undefined; Class::COUNT],
        ticks,
        nop,
        promise,
        promise_then,
        module: undefined,
    };
    node_state(c).borrow_mut().stream_intrinsics = Some(intrinsics);
    let emitter = get(c, global, "__nodeEventEmitter")?;
    let buffer = super::buffer_shared_vm::fast_buffer_constructor(c)?;
    let stream = legacy::build(c, emitter)?;
    let readable_state = state::build_readable_state(c)?;
    let writable_state = state::build_writable_state(c)?;
    let readable = readable::build(c, stream, readable_state)?;
    let writable = writable::build(c, stream, writable_state)?;
    let duplex = duplex::build_duplex(c, readable, writable)?;
    super::webstreams_shared_vm::adapters::install(c, readable, writable, duplex)?;
    let transform = duplex::build_transform(c, duplex)?;
    let pass_through = duplex::build_pass_through(c, transform)?;
    let duplex_side = duplex::build_duplex_side(c, duplex)?;
    for (class, value) in [
        (Class::Emitter, emitter),
        (Class::Stream, stream),
        (Class::Readable, readable),
        (Class::Writable, writable),
        (Class::Duplex, duplex),
        (Class::Transform, transform),
        (Class::PassThrough, pass_through),
        (Class::ReadableState, readable_state),
        (Class::WritableState, writable_state),
        (Class::Buffer, buffer),
        (Class::DuplexSide, duplex_side),
    ] {
        intrinsics.classes[class as usize] = c.retain(value)?;
    }
    node_state(c).borrow_mut().stream_intrinsics = Some(intrinsics);
    exports(
        c,
        stream,
        readable,
        writable,
        duplex,
        transform,
        pass_through,
    )?;
    intrinsics.module = c.retain(stream)?;
    node_state(c).borrow_mut().stream_intrinsics = Some(intrinsics);
    Ok(stream)
}

fn exports(
    c: &mut Context<'_>,
    stream: RootId,
    readable: RootId,
    writable: RootId,
    duplex: RootId,
    transform: RootId,
    pass_through: RootId,
) -> Result<(), RootedError> {
    utils::define_predicates(c, stream, utils::PUBLIC_PREDICATES)?;
    for (name, value) in [
        ("Readable", readable),
        ("Writable", writable),
        ("Duplex", duplex),
        ("Transform", transform),
        ("PassThrough", pass_through),
    ] {
        let key = c.string_rooted(name);
        c.define_data_property_rooted(stream, key, value, true, true, true)?;
    }
    define_methods(
        c,
        stream,
        &[
            (
                Key::Name("duplexPair"),
                crate::host::shared_vm::marked_operation!("streamDuplexPair"),
                "duplexPair",
            ),
            (
                Key::Name("pipeline"),
                crate::host::shared_vm::marked_operation!("streamPipeline"),
                "pipeline",
            ),
            (
                Key::Name("addAbortSignal"),
                crate::host::shared_vm::marked_operation!("streamAddAbortSignal"),
                "addAbortSignal",
            ),
            (
                Key::Name("finished"),
                crate::host::shared_vm::marked_operation!("streamFinished"),
                "eos",
            ),
            (
                Key::Name("destroy"),
                crate::host::shared_vm::marked_operation!("streamDestroyer"),
                "destroyer",
            ),
            (
                Key::Name("setDefaultHighWaterMark"),
                crate::host::shared_vm::marked_operation!("streamSetDefaultHighWaterMark"),
                "setDefaultHighWaterMark",
            ),
            (
                Key::Name("getDefaultHighWaterMark"),
                crate::host::shared_vm::marked_operation!("streamGetDefaultHighWaterMark"),
                "getDefaultHighWaterMark",
            ),
        ],
    )?;
    let promises = promises_module(c)?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("streamConstant"),
        "get",
        promises,
    )?;
    let key = c.string_rooted("promises");
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(true),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(stream, key, fields)?;
    for (name, member) in [("pipeline", "pipeline"), ("finished", "finished")] {
        let target = get(c, stream, name)?;
        let value = get(c, promises, member)?;
        custom_promisify(c, target, value)?;
    }
    let key = c.string_rooted("Stream");
    c.define_data_property_rooted(stream, key, stream, true, true, true)?;
    define_methods(
        c,
        stream,
        &[
            (
                Key::Name("_isArrayBufferView"),
                crate::host::shared_vm::marked_operation!("streamIsArrayBufferView"),
                "isView",
            ),
            (
                Key::Name("_isUint8Array"),
                crate::host::shared_vm::marked_operation!("streamIsUint8Array"),
                "isUint8Array",
            ),
            (
                Key::Name("_uint8ArrayToBuffer"),
                crate::host::shared_vm::marked_operation!("streamUint8ArrayToBuffer"),
                "_uint8ArrayToBuffer",
            ),
        ],
    )?;
    Ok(())
}

/// `util.promisify.custom` on `target`: an enumerable getter of its promise form.
fn custom_promisify(c: &mut Context<'_>, target: RootId, value: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let description = c.string_rooted("nodejs.util.promisify.custom");
    let key = call_method(c, symbol, "for", &[description])?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("streamConstant"),
        "get",
        value,
    )?;
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(true),
        configurable: Some(false),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

/// `stream/promises`: `finished` and `pipeline` returning promises.
fn promises_module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    define_methods(
        c,
        module,
        &[
            (
                Key::Name("finished"),
                crate::host::shared_vm::marked_operation!("streamPromisesFinished"),
                "finished",
            ),
            (
                Key::Name("pipeline"),
                crate::host::shared_vm::marked_operation!("streamPromisesPipeline"),
                "pipeline",
            ),
        ],
    )?;
    Ok(module)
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

/// Node's `internal/streams/*` modules (under `--expose-internals`), as the exports
/// those modules have.
pub(crate) fn internal_streams_module(c: &mut Context<'_>, name: &str) -> Outcome {
    let stream = module(c)?;
    match name {
        "internal/streams/readable" => get(c, stream, "Readable"),
        "internal/streams/writable" => get(c, stream, "Writable"),
        "internal/streams/duplex" => get(c, stream, "Duplex"),
        "internal/streams/transform" => get(c, stream, "Transform"),
        "internal/streams/passthrough" => get(c, stream, "PassThrough"),
        "internal/streams/end-of-stream" => get(c, stream, "finished"),
        _ => internal_module(c, name),
    }
}

/// An internal module's export object, made once and kept in the builtin cache.
fn internal_module(c: &mut Context<'_>, relative: &str) -> Outcome {
    let key = format!("\0stream:{relative}");
    let shared = node_state(c);
    if let Some(module) = shared.borrow().builtin_cache.get(&key).copied() {
        return Ok(module);
    }
    let stream = module(c)?;
    let module = c.object_rooted()?;
    let members: &[(&str, crate::host::shared_vm::MarkedOperation, &str)] = match relative {
        "internal/streams/legacy" => &[(
            "prependListener",
            crate::host::shared_vm::marked_operation!("streamPrependListener"),
            "prependListener",
        )],
        "internal/streams/state" => &[
            (
                "getHighWaterMark",
                crate::host::shared_vm::marked_operation!("streamGetHighWaterMark"),
                "getHighWaterMark",
            ),
            (
                "getDefaultHighWaterMark",
                crate::host::shared_vm::marked_operation!("streamGetDefaultHighWaterMark"),
                "getDefaultHighWaterMark",
            ),
            (
                "setDefaultHighWaterMark",
                crate::host::shared_vm::marked_operation!("streamSetDefaultHighWaterMark"),
                "setDefaultHighWaterMark",
            ),
        ],
        "internal/streams/destroy" => &[
            (
                "construct",
                crate::host::shared_vm::marked_operation!("streamConstructImpl"),
                "construct",
            ),
            (
                "destroyer",
                crate::host::shared_vm::marked_operation!("streamDestroyer"),
                "destroyer",
            ),
            (
                "destroy",
                crate::host::shared_vm::marked_operation!("streamDestroy"),
                "destroy",
            ),
            (
                "undestroy",
                crate::host::shared_vm::marked_operation!("streamUndestroy"),
                "undestroy",
            ),
            (
                "errorOrDestroy",
                crate::host::shared_vm::marked_operation!("streamErrorOrDestroy"),
                "errorOrDestroy",
            ),
        ],
        "internal/streams/pipeline" => &[
            (
                "pipelineImpl",
                crate::host::shared_vm::marked_operation!("streamPipelineImpl"),
                "pipelineImpl",
            ),
            (
                "pipeline",
                crate::host::shared_vm::marked_operation!("streamPipeline"),
                "pipeline",
            ),
        ],
        "internal/streams/add-abort-signal" => &[
            (
                "addAbortSignal",
                crate::host::shared_vm::marked_operation!("streamAddAbortSignal"),
                "addAbortSignal",
            ),
            (
                "addAbortSignalNoValidate",
                crate::host::shared_vm::marked_operation!("streamAddAbortSignalNoValidate"),
                "",
            ),
        ],
        _ => &[],
    };
    for &(name, operation, function_name) in members {
        let function = c.host_function_named(operation.id(), function_name)?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(module, key, function, true, true, true)?;
    }
    if relative == "internal/streams/legacy" {
        let key = c.string_rooted("Stream");
        c.define_data_property_rooted(module, key, stream, true, true, true)?;
    }
    if relative == "internal/streams/utils" {
        utils::define_utils_exports(c, module)?;
    }
    let retained = c.retain(module)?;
    shared.borrow_mut().builtin_cache.insert(key, retained);
    Ok(module)
}
