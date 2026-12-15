//! `Duplex` (a readable with a writable half), `Transform` and `PassThrough`.

use super::errors::{self, StreamError};
use super::readable::{adopt_options, needs_new, shape_events, READABLE_EVENTS};
use super::state::{self, change};
use super::writable::{WRITABLE_EVENTS, WRITABLE_OPTIONS};
use super::{get_slot, intrinsic, next_tick, number, on, put_bool, put_slot, Class, Slot};
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, FunctionName, Key as MemberKey, Member, Method, MethodData,
};
use crate::modules::js::{
    arg, call_method, captures, closure, get, is_nullish, methods, put, Context, Outcome,
    THIRD_ARGUMENT,
};
use quench_runtime::{RootId, RootedError};

/// `new Duplex(options)`.
pub(crate) fn constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    if let Some(class) = needs_new(c, this, Class::Duplex)? {
        return c.construct_rooted(class, class, &[options]);
    }
    initialize(c, this, options)?;
    Ok(c.undefined())
}

/// The events a Duplex listens for: `close` and `error` first, then each half's, once.
fn duplex_events() -> Vec<&'static str> {
    ["close", "error"]
        .into_iter()
        .chain(
            WRITABLE_EVENTS
                .iter()
                .copied()
                .filter(|event| !matches!(*event, "close" | "error")),
        )
        .chain(
            READABLE_EVENTS
                .iter()
                .copied()
                .filter(|event| !matches!(*event, "close" | "error")),
        )
        .collect()
}

fn initialize(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    shape_events(c, this, &duplex_events())?;
    let readable = state::create(c, Class::ReadableState, options, this, true)?;
    put(c, this, "_readableState", readable)?;
    let writable = state::create(c, Class::WritableState, options, this, true)?;
    put(c, this, "_writableState", writable)?;
    if c.truthy_rooted(options)? {
        apply_options(c, this, (readable, writable), options)?;
    } else {
        put_bool(c, this, "allowHalfOpen", true)?;
    }
    let stream = intrinsic(c, |i| i.class(Class::Stream))?;
    c.call_rooted(stream, this, &[options])?;
    super::destroy::construct_if_defined(c, this)
}

/// Applies the Duplex options: `allowHalfOpen`, the `readable`/`writable` opt-outs, the adopted
/// `read`/`write` methods and the `signal`.
fn apply_options(
    c: &mut Context<'_>,
    this: RootId,
    (readable, writable): (RootId, RootId),
    options: RootId,
) -> Result<(), RootedError> {
    let no = c.boolean(false);
    let half_open = get(c, options, "allowHalfOpen")?;
    let allow = !c.strict_equal_rooted(half_open, no)?;
    put_bool(c, this, "allowHalfOpen", allow)?;
    let readable_option = get(c, options, "readable")?;
    if c.strict_equal_rooted(readable_option, no)? {
        put(c, readable, "readable", no)?;
        change(
            c,
            readable,
            state::readable::ENDED | state::readable::END_EMITTED,
            0,
        )?;
    }
    let writable_option = get(c, options, "writable")?;
    if c.strict_equal_rooted(writable_option, no)? {
        put(c, writable, "writable", no)?;
        let closed = state::writable::ENDING | state::writable::ENDED | state::writable::FINISHED;
        change(c, writable, closed, 0)?;
    }
    adopt_options(c, this, options, &[("read", "_read")])?;
    adopt_options(c, this, options, WRITABLE_OPTIONS)?;
    let signal = get(c, options, "signal")?;
    if c.truthy_rooted(signal)? {
        super::utils::add_abort_signal(c, signal, this)?;
    }
    Ok(())
}

/// The Writable accessors a Duplex shares, by the same functions.
const SHARED_WRITABLE_ACCESSORS: &[&str] = &[
    "writable",
    "writableHighWaterMark",
    "writableObjectMode",
    "writableBuffer",
    "writableLength",
    "writableFinished",
    "writableCorked",
    "writableEnded",
    "writableNeedDrain",
];

pub(crate) fn build_duplex(c: &mut Context<'_>, readable: RootId, writable: RootId) -> Outcome {
    let constructor =
        c.host_constructor_named(crate::host::shared_vm::operation!("streamDuplex"), "Duplex")?;
    let prototype = get(c, constructor, "prototype")?;
    let readable_prototype = get(c, readable, "prototype")?;
    c.set_prototype_rooted(prototype, readable_prototype)?;
    c.set_prototype_rooted(constructor, readable)?;
    let writable_prototype = get(c, writable, "prototype")?;
    for key in c.enumerable_own_keys_rooted(writable_prototype, false, false)? {
        let current = c.get_property_rooted(prototype, key)?;
        if !c.truthy_rooted(current)? {
            let value = c.get_property_rooted(writable_prototype, key)?;
            c.set_property_rooted(prototype, key, value, prototype)?;
        }
    }
    let destroy = get(c, writable_prototype, "destroy")?;
    put(c, prototype, "destroy", destroy)?;
    for name in SHARED_WRITABLE_ACCESSORS {
        let key = c.string_rooted(name);
        let fields = c
            .own_property_fields_rooted(writable_prototype, key)?
            .ok_or_else(|| RootedError::host("Writable accessor missing"))?;
        c.define_property_fields_rooted(prototype, key, fields)?;
    }
    super::utils::define_stream_accessors(c, prototype, super::utils::DUPLEX_ACCESSORS)?;
    Ok(constructor)
}

/// `new Transform(options)`.
pub(crate) fn transform(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    if let Some(class) = needs_new(c, this, Class::Transform)? {
        return c.construct_rooted(class, class, &[options]);
    }
    initialize_transform(c, this, options)?;
    Ok(c.undefined())
}

/// A Transform whose `readableHighWaterMark` is zero: a copy of the options with no
/// `highWaterMark`, a zero readable mark and the writable mark (zero when absent); else `options`.
fn zero_mark_options(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let mark = state::high_water_mark(c, false, options, "readableHighWaterMark", true)?;
    if mark != 0.0 {
        return Ok(options);
    }
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let copy = c.object_rooted()?;
    let copy = call_method(c, object, "assign", &[copy, options])?;
    let null = c.null();
    put(c, copy, "highWaterMark", null)?;
    let zero = c.number(0.0);
    put(c, copy, "readableHighWaterMark", zero)?;
    let writable_mark = get(c, options, "writableHighWaterMark")?;
    let writable_mark = if c.truthy_rooted(writable_mark)? {
        writable_mark
    } else {
        zero
    };
    put(c, copy, "writableHighWaterMark", writable_mark)?;
    Ok(copy)
}

fn initialize_transform(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let options = if c.truthy_rooted(options)? {
        zero_mark_options(c, options)?
    } else {
        options
    };
    initialize(c, this, options)?;
    let readable = get(c, this, "_readableState")?;
    change(c, readable, 0, state::readable::SYNC)?;
    let null = c.null();
    put_slot(c, this, Slot::Callback, null)?;
    if c.truthy_rooted(options)? {
        adopt_options(
            c,
            this,
            options,
            &[("transform", "_transform"), ("flush", "_flush")],
        )?;
    }
    let prefinish = c.host_function_named(
        crate::host::shared_vm::operation!("streamTransformPrefinish"),
        "prefinish",
    )?;
    on(c, this, "prefinish", prefinish)
}

/// The `prefinish` listener: flush unless `_final` was replaced.
pub(crate) fn transform_prefinish(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let transform = intrinsic(c, |i| i.class(Class::Transform))?;
    let prototype = get(c, transform, "prototype")?;
    let original = get(c, prototype, "_final")?;
    let current = get(c, this, "_final")?;
    if !c.strict_equal_rooted(current, original)? {
        let undefined = c.undefined();
        transform_final(c, this, &[undefined])?;
    }
    Ok(c.undefined())
}

/// `Transform.prototype._final(cb)`: flush, then end the readable half.
pub(crate) fn transform_final(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    let flush = get(c, this, "_flush")?;
    let destroyed = get(c, this, "destroyed")?;
    if c.is_callable_rooted(flush)? && !c.truthy_rooted(destroyed)? {
        let done = closure(
            c,
            crate::host::shared_vm::operation!("streamTransformFlushed"),
            "",
            &[this, callback],
        )?;
        c.call_rooted(flush, this, &[done])?;
    } else {
        end_readable_half(c, this, callback)?;
    }
    Ok(c.undefined())
}

fn end_readable_half(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let null = c.null();
    call_method(c, stream, "push", &[null])?;
    if c.truthy_rooted(callback)? {
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[])?;
    }
    Ok(())
}

/// The callback `_flush` receives.
pub(crate) fn transform_flushed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, callback] = captures(c)?;
    let (error, data) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(error)? {
        if c.truthy_rooted(callback)? {
            let undefined = c.undefined();
            c.call_rooted(callback, undefined, &[error])?;
        } else {
            call_method(c, stream, "destroy", &[error])?;
        }
        return Ok(c.undefined());
    }
    if !is_nullish(c, data) {
        call_method(c, stream, "push", &[data])?;
    }
    end_readable_half(c, stream, callback)?;
    Ok(c.undefined())
}

pub(crate) fn default_transform(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(errors::throw(
        c,
        StreamError::MethodNotImplemented("_transform()"),
    ))
}

/// `Transform.prototype._write(chunk, encoding, callback)`.
pub(crate) fn transform_write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, encoding, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    let readable = get(c, this, "_readableState")?;
    let length = get(c, readable, "length")?;
    let done = closure(
        c,
        crate::host::shared_vm::operation!("streamTransformDone"),
        "",
        &[this, callback, length],
    )?;
    call_method(c, this, "_transform", &[chunk, encoding, done])?;
    Ok(c.undefined())
}

/// The callback `_transform` receives.
pub(crate) fn transform_done(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, callback, length] = captures(c)?;
    let (error, value) = (arg(c, args, 0), arg(c, args, 1));
    let undefined = c.undefined();
    if c.truthy_rooted(error)? {
        c.call_rooted(callback, undefined, &[error])?;
        return Ok(undefined);
    }
    if !is_nullish(c, value) {
        call_method(c, stream, "push", &[value])?;
    }
    let readable = get(c, stream, "_readableState")?;
    let writable = get(c, stream, "_writableState")?;
    if state::has(c, readable, state::readable::ENDED)? {
        next_tick(c, callback, &[])?;
        return Ok(undefined);
    }
    let current = number(c, readable, "length")?;
    let ready = state::has(c, writable, state::writable::ENDED)?
        || c.to_number(length)? == current
        || current < number(c, readable, "highWaterMark")?;
    if ready {
        c.call_rooted(callback, undefined, &[])?;
    } else {
        put_slot(c, stream, Slot::Callback, callback)?;
    }
    Ok(undefined)
}

/// `Transform.prototype._read()`: release the write waiting for buffer room.
pub(crate) fn transform_read(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let callback = get_slot(c, this, Slot::Callback)?;
    if c.truthy_rooted(callback)? {
        let null = c.null();
        put_slot(c, this, Slot::Callback, null)?;
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn build_transform(c: &mut Context<'_>, duplex: RootId) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamTransform"),
        "Transform",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let duplex_prototype = get(c, duplex, "prototype")?;
    c.set_prototype_rooted(prototype, duplex_prototype)?;
    c.set_prototype_rooted(constructor, duplex)?;
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("_final"),
                crate::host::shared_vm::marked_operation!("streamTransformFinal"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("final")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("_transform"),
                crate::host::shared_vm::marked_operation!("streamTransformDefault"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("_write"),
                crate::host::shared_vm::marked_operation!("streamTransformWrite"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("_read"),
                crate::host::shared_vm::marked_operation!("streamTransformRead"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    Ok(constructor)
}

/// `new PassThrough(options)`.
pub(crate) fn pass_through(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    if let Some(class) = needs_new(c, this, Class::PassThrough)? {
        return c.construct_rooted(class, class, &[options]);
    }
    initialize_transform(c, this, options)?;
    Ok(c.undefined())
}

/// `PassThrough.prototype._transform(chunk, encoding, cb)`: `cb(null, chunk)`.
pub(crate) fn pass_through_transform(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, THIRD_ARGUMENT));
    let null = c.null();
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[null, chunk])?;
    Ok(undefined)
}

pub(crate) fn build_pass_through(c: &mut Context<'_>, transform: RootId) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamPassThrough"),
        "PassThrough",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let transform_prototype = get(c, transform, "prototype")?;
    c.set_prototype_rooted(prototype, transform_prototype)?;
    c.set_prototype_rooted(constructor, transform)?;
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Name("_transform"),
            crate::host::shared_vm::marked_operation!("streamPassThroughTransform"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    Ok(constructor)
}

/// `new DuplexSide(options)`: one end of a `duplexPair`.
pub(crate) fn duplex_side(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    initialize(c, this, options)?;
    let null = c.null();
    put_slot(c, this, Slot::PairCallback, null)?;
    put_slot(c, this, Slot::OtherSide, null)?;
    Ok(c.undefined())
}

/// `DuplexSide.prototype._read()`: release the other side's waiting write.
pub(crate) fn side_read(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let callback = get_slot(c, this, Slot::PairCallback)?;
    if c.truthy_rooted(callback)? {
        let null = c.null();
        put_slot(c, this, Slot::PairCallback, null)?;
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[])?;
    }
    Ok(c.undefined())
}

/// `DuplexSide.prototype._write(chunk, encoding, callback)`: hand the chunk to the other
/// side, which calls back once its reader takes more.
pub(crate) fn side_write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, THIRD_ARGUMENT));
    if number(c, chunk, "length")? == 0.0 {
        next_tick(c, callback, &[])?;
    } else {
        let other = get_slot(c, this, Slot::OtherSide)?;
        call_method(c, other, "push", &[chunk])?;
        put_slot(c, other, Slot::PairCallback, callback)?;
    }
    Ok(c.undefined())
}

/// `DuplexSide.prototype._final(callback)`: end the other side's readable half.
pub(crate) fn side_final(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    let other = get_slot(c, this, Slot::OtherSide)?;
    on(c, other, "end", callback)?;
    let null = c.null();
    call_method(c, other, "push", &[null])?;
    Ok(c.undefined())
}

pub(crate) fn build_duplex_side(c: &mut Context<'_>, duplex: RootId) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamDuplexSide"),
        "DuplexSide",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let duplex_prototype = get(c, duplex, "prototype")?;
    c.set_prototype_rooted(prototype, duplex_prototype)?;
    c.set_prototype_rooted(constructor, duplex)?;
    methods(
        c,
        prototype,
        &[
            ("_read", marked_operation!("streamDuplexSideRead")),
            ("_write", marked_operation!("streamDuplexSideWrite")),
            ("_final", marked_operation!("streamDuplexSideFinal")),
        ],
    )?;
    Ok(constructor)
}

/// `duplexPair(options)`: two duplexes, each writing into the other's readable half.
pub(crate) fn duplex_pair(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    let side = intrinsic(c, |i| i.class(Class::DuplexSide))?;
    let first = c.construct_rooted(side, side, &[options])?;
    let second = c.construct_rooted(side, side, &[options])?;
    put_slot(c, first, Slot::OtherSide, second)?;
    put_slot(c, second, Slot::OtherSide, first)?;
    c.array_rooted(&[first, second])
}
