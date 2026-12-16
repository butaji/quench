//! `Writable`: construction, the writable accessors, and the methods that act on the whole stream
//! (cork, default encoding, destroy). The write path and the end/finish protocol live in the
//! child modules.

#[path = "writable/accept.rs"]
mod accept;
#[path = "writable/buffer.rs"]
mod buffer;
#[path = "writable/completion.rs"]
mod completion;
#[path = "writable/finish.rs"]
mod finish;
#[path = "writable/prototype.rs"]
mod prototype;

pub(crate) use buffer::{error_buffer_tick, writev_callback};
pub(crate) use completion::{after_write_tick_info, on_write};
pub(crate) use finish::{finish_if_needed_tick, finish_tick, on_final};
pub(crate) use prototype::build;

use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, abort_error};
use self::accept::{write_chunk, Written};
use self::buffer::clear_buffer;
use self::completion::{after_write, on_write_error};
use self::finish::{end_stream, finish_maybe, settle_end_callback, write_final_chunk};
use super::destroy::{self, error_or_destroy};
use super::eos;
use super::errors::{self, StreamError};
use super::readable::{
    adopt_options, encode, is_buffer, is_view, length_of, needs_new, shape_events, view_to_buffer,
};
use super::state::{self, bits, change, reset_buffer, writable::*};
use super::utils;
use super::{
    attempt, emit, get_slot, inherit, intrinsic, next_tick, number, put_number, put_slot, tick,
    Class, Slot, Tick,
};
use crate::modules::js::{
    arg, call_method, captures, closure, get, is_null, is_nullish, is_string, put, Context,
    Outcome, FOURTH_ARGUMENT, THIRD_ARGUMENT,
};
use quench_runtime::{RootId, RootedError};
use crate::modules::node_errors_shared_vm::ensure;

pub(crate) const WRITABLE_EVENTS: &[&str] = &["close", "error", "prefinish", "finish", "drain"];

pub(crate) fn state_of(c: &mut Context<'_>, stream: RootId) -> Outcome {
    get(c, stream, "_writableState")
}

/// The options a writable adopts as its implementation.
pub(crate) const WRITABLE_OPTIONS: &[(&str, &str)] = &[
    ("write", "_write"),
    ("writev", "_writev"),
    ("destroy", "_destroy"),
    ("final", "_final"),
    ("construct", "_construct"),
];

/// `new Writable(options)`.
pub(crate) fn constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    if let Some(class) = needs_new(c, this, Class::Writable)? {
        return c.construct_rooted(class, class, &[options]);
    }
    shape_events(c, this, WRITABLE_EVENTS)?;
    let state = state::create(c, Class::WritableState, options, this, false)?;
    put(c, this, "_writableState", state)?;
    if c.truthy_rooted(options)? {
        adopt_options(c, this, options, WRITABLE_OPTIONS)?;
        let signal = get(c, options, "signal")?;
        if c.truthy_rooted(signal)? {
            utils::add_abort_signal(c, signal, this)?;
        }
    }
    let stream = intrinsic(c, |i| i.class(Class::Stream))?;
    c.call_rooted(stream, this, &[options])?;
    destroy::construct_if_defined(c, this)?;
    Ok(c.undefined())
}

/// `Writable[Symbol.hasInstance](object)`: a Duplex's writable half counts as a Writable.
pub(crate) fn has_instance(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let object = arg(c, args, 0);
    let global = c.global_root()?;
    let function = get(c, global, "Function")?;
    let prototype = get(c, function, "prototype")?;
    let intrinsics = intrinsic(c, |i| *i)?;
    let ordinary = c.get_property_rooted(prototype, intrinsics.slot(Slot::HasInstance))?;
    let result = c.call_rooted(ordinary, this, &[object])?;
    if c.truthy_rooted(result)? {
        return Ok(c.boolean(true));
    }
    let writable = intrinsics.class(Class::Writable);
    if !c.strict_equal_rooted(this, writable)? {
        return Ok(c.boolean(false));
    }
    if !c.truthy_rooted(object)? {
        return Ok(object);
    }
    let state = get(c, object, "_writableState")?;
    if !c.is_object_rooted(state)? {
        return Ok(c.boolean(false));
    }
    let class = intrinsics.class(Class::WritableState);
    let instance = c.instance_of_rooted(state, class)?;
    Ok(c.boolean(instance))
}

/// `WritableState.prototype[kOnConstructed](stream)`.
pub(crate) fn on_constructed(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    if !state::has(c, this, WRITING)? {
        clear_buffer(c, stream, this)?;
    }
    if state::has(c, this, ENDING)? {
        finish_maybe(c, stream, this, false)?;
    }
    Ok(c.undefined())
}

pub(crate) fn pipe(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let error = errors::create(c, StreamError::CannotPipe)?;
    error_or_destroy(c, this, error, false)?;
    Ok(c.undefined())
}

pub(crate) fn cork(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    change(c, state, CORKED, 0)?;
    let corked = number(c, state, "corked")?;
    put_number(c, state, "corked", corked + 1.0)?;
    Ok(c.undefined())
}

pub(crate) fn uncork(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    let corked = number(c, state, "corked")?;
    if corked != 0.0 && !corked.is_nan() {
        put_number(c, state, "corked", corked - 1.0)?;
        if corked - 1.0 == 0.0 {
            change(c, state, 0, CORKED)?;
        }
        if !state::has(c, state, WRITING)? {
            clear_buffer(c, this, state)?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn set_default_encoding(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let mut encoding = arg(c, args, 0);
    if is_string(c, encoding) {
        encoding = call_method(c, encoding, "toLowerCase", &[])?;
    }
    let name = c.string_text(encoding)?;
    if !name.as_deref().is_some_and(state::is_encoding) {
        let shown = c.to_string(encoding)?;
        return Err(errors::throw(c, StreamError::UnknownEncoding(shown)));
    }
    let state = state_of(c, this)?;
    put(c, state, "defaultEncoding", encoding)?;
    Ok(this)
}

pub(crate) fn write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, mut encoding, mut callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    if !is_nullish(c, encoding) && c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.null();
    }
    let more = matches!(
        write_chunk(c, this, chunk, encoding, callback)?,
        Written::More(true)
    );
    Ok(c.boolean(more))
}

pub(crate) fn default_write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, encoding, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    let writev = get(c, this, "_writev")?;
    ensure(!c.truthy_rooted(writev)?, || errors::throw(
            c,
            StreamError::MethodNotImplemented("_write()"),
        ))?;
    let request = c.object_rooted()?;
    put(c, request, "chunk", chunk)?;
    put(c, request, "encoding", encoding)?;
    let list = c.array_rooted(&[request])?;
    c.call_rooted(writev, this, &[list, callback])?;
    Ok(c.undefined())
}

/// `Writable.prototype.end(chunk, encoding, cb)`.
pub(crate) fn end(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    let (mut chunk, mut encoding, mut callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    if c.is_callable_rooted(chunk)? {
        callback = chunk;
        chunk = c.null();
        encoding = c.null();
    } else if c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.null();
    }
    let mut error = write_final_chunk(c, this, chunk, encoding)?;
    if state::has(c, state, CORKED)? {
        put_number(c, state, "corked", 1.0)?;
        call_method(c, this, "uncork", &[])?;
    }
    if error.is_none() {
        error = end_stream(c, this, state)?;
    }
    settle_end_callback(c, state, callback, error)?;
    Ok(this)
}

pub(crate) fn after_write_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, state, count, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    let count = c.to_number(count)?;
    after_write(c, stream, state, count, callback)?;
    Ok(c.undefined())
}

pub(crate) fn on_write_error_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, state, error, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    on_write_error(c, stream, state, error, callback)?;
    Ok(c.undefined())
}

/// `Writable.prototype.destroy(err, cb)`: fail buffered writes on the next tick.
pub(crate) fn destroy(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    let field = bits(c, state)?;
    if field & (BUFFERED | ON_FINISHED) != 0 && field & state::DESTROYED == 0 {
        tick(c, Tick::ErrorBuffer, &[state])?;
    }
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    destroy::destroy_with(c, this, error, callback)?;
    Ok(this)
}

/// `Writable.prototype[Symbol.asyncDispose]()`.
pub(crate) fn async_dispose(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let destroyed = get(c, this, "destroyed")?;
    let mut error = c.undefined();
    if !c.truthy_rooted(destroyed)? {
        let finished = get(c, this, "writableFinished")?;
        error = if c.truthy_rooted(finished)? {
            c.null()
        } else {
            abort_error(c, ABORTED, AbortLayout::CodeName, None, None)?
        };
        call_method(c, this, "destroy", &[error])?;
    }
    eos::settle_when_finished(c, this, error, eos::Tolerated::Aborts)
}
