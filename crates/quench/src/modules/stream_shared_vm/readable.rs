//! `Readable`: buffering, flowing and paused modes, piping, and the readable accessors. The
//! constructor and the shared helpers live here; each behaviour family is a child module.

use super::destroy::{self, error_or_destroy};
use super::errors::{self, StreamError};
use super::state::{self, bits, change, readable::*};
use super::{
    Class, Key, Slot, Tick, define_methods, emit, get_slot, intrinsic, listener_count, next_tick,
    number, on, once, put_bool, put_number, remove_listener, tick,
};
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, is_null, is_nullish, is_string,
    is_undefined, put,
};
use crate::{modules::buffer_shared_vm::view_bytes, modules::js::node_state};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

#[path = "readable/build.rs"]
mod build;
#[path = "readable/chunk.rs"]
mod chunk;
#[path = "readable/emit.rs"]
mod emit;
#[path = "readable/end.rs"]
mod end;
#[path = "readable/flow.rs"]
mod flow;
#[path = "readable/listen.rs"]
mod listen;
#[path = "readable/pipe.rs"]
mod pipe;
#[path = "readable/push.rs"]
mod push;
#[path = "readable/read.rs"]
mod read;
#[path = "readable/wrap.rs"]
mod wrap;

pub(crate) use build::*;
pub(crate) use chunk::*;
pub(crate) use emit::*;
pub(crate) use end::*;
pub(crate) use flow::*;
pub(crate) use listen::*;
pub(crate) use pipe::*;
pub(crate) use push::*;
pub(crate) use read::*;
pub(crate) use wrap::*;

/// The events a new stream's listener store names (Node's shape hint).
pub(crate) const READABLE_EVENTS: &[&str] = &["close", "error", "data", "end", "readable"];

pub(crate) fn state_of(c: &mut Context<'_>, stream: RootId) -> Outcome {
    get(c, stream, "_readableState")
}

/// `this._events ??= { ...events: undefined }`.
pub(crate) fn shape_events(
    c: &mut Context<'_>,
    stream: RootId,
    events: &[&str],
) -> Result<(), RootedError> {
    let current = get(c, stream, "_events")?;
    if !is_nullish(c, current) {
        return Ok(());
    }
    let store = c.object_rooted()?;
    let undefined = c.undefined();
    for event in events {
        put(c, store, event, undefined)?;
    }
    put(c, stream, "_events", store)
}

/// Assigns each function-valued option to the stream member it implements.
pub(crate) fn adopt_options(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    members: &[(&str, &str)],
) -> Result<(), RootedError> {
    for &(option, member) in members {
        let value = get(c, options, option)?;
        if c.is_callable_rooted(value)? {
            put(c, stream, member, value)?;
        }
    }
    Ok(())
}

/// Whether the constructor was reached without `new` on a receiver that is no instance of
/// `class`: Node then constructs one.
pub(crate) fn needs_new(
    c: &mut Context<'_>,
    this: RootId,
    class: Class,
) -> Result<Option<RootId>, RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(None);
    }
    let constructor = intrinsic(c, |i| i.class(class))?;
    if c.is_object_rooted(this)? && c.instance_of_rooted(this, constructor)? {
        return Ok(None);
    }
    Ok(Some(constructor))
}

/// `new Readable(options)`.
pub(crate) fn constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    if let Some(class) = needs_new(c, this, Class::Readable)? {
        return c.construct_rooted(class, class, &[options]);
    }
    shape_events(c, this, READABLE_EVENTS)?;
    let state = state::create(c, Class::ReadableState, options, this, false)?;
    put(c, this, "_readableState", state)?;
    if c.truthy_rooted(options)? {
        adopt_options(
            c,
            this,
            options,
            &[
                ("read", "_read"),
                ("destroy", "_destroy"),
                ("construct", "_construct"),
            ],
        )?;
        let signal = get(c, options, "signal")?;
        if c.truthy_rooted(signal)? {
            super::utils::add_abort_signal(c, signal, this)?;
        }
    }
    let stream = intrinsic(c, |i| i.class(Class::Stream))?;
    c.call_rooted(stream, this, &[options])?;
    destroy::construct_if_defined(c, this)?;
    Ok(c.undefined())
}

/// `ReadableState.prototype[kOnConstructed](stream)`.
pub(crate) fn on_constructed(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    if state::has(c, this, NEED_READABLE)? {
        maybe_read_more(c, stream, this)?;
    }
    Ok(c.undefined())
}

pub(crate) fn default_destroy(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])?;
    Ok(undefined)
}
