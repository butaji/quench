//! `ReadableState` and `WritableState`: the bit layouts of a stream's `kState` field, the
//! accessors projecting it, and the high water mark policy.

use super::errors::{self, StreamError};
use super::{
    Class, Key, Slot, define_accessor, define_methods, get_slot, intrinsic, put_number, put_slot,
};
use crate::modules::js::{
    Context, FOURTH_ARGUMENT, Outcome, THIRD_ARGUMENT, arg, call_method, closure, get, is_nullish,
    is_undefined, put,
};
use quench_runtime::{RootId, RootedError};

#[path = "state/accessors.rs"]
mod accessors;
#[path = "state/fields.rs"]
mod fields;
#[path = "state/highwater.rs"]
mod highwater;
#[path = "state/options.rs"]
mod options;

pub(crate) use accessors::*;
use fields::*;
pub(crate) use highwater::*;
pub(crate) use options::*;

/// Bits both states share (`internal/streams/utils`).
pub(crate) const OBJECT_MODE: u32 = 1 << 0; // AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): make the stream lifecycle a Rust enum and derive these bit constants as its projection, not the authority.
pub(crate) const ERROR_EMITTED: u32 = 1 << 1;
pub(crate) const AUTO_DESTROY: u32 = 1 << 2;
pub(crate) const EMIT_CLOSE: u32 = 1 << 3;
pub(crate) const DESTROYED: u32 = 1 << 4;
pub(crate) const CLOSED: u32 = 1 << 5;
pub(crate) const CLOSE_EMITTED: u32 = 1 << 6;
pub(crate) const ERRORED: u32 = 1 << 7;
pub(crate) const CONSTRUCTED: u32 = 1 << 8;

/// `ReadableState`'s own bits.
pub(crate) mod readable {
    pub(crate) const ENDED: u32 = 1 << 9;
    pub(crate) const END_EMITTED: u32 = 1 << 10;
    pub(crate) const READING: u32 = 1 << 11;
    pub(crate) const SYNC: u32 = 1 << 12;
    pub(crate) const NEED_READABLE: u32 = 1 << 13;
    pub(crate) const EMITTED_READABLE: u32 = 1 << 14;
    pub(crate) const READABLE_LISTENING: u32 = 1 << 15;
    pub(crate) const RESUME_SCHEDULED: u32 = 1 << 16;
    pub(crate) const MULTI_AWAIT_DRAIN: u32 = 1 << 17;
    pub(crate) const READING_MORE: u32 = 1 << 18;
    pub(crate) const DATA_EMITTED: u32 = 1 << 19;
    pub(crate) const DEFAULT_UTF8_ENCODING: u32 = 1 << 20;
    pub(crate) const DECODER: u32 = 1 << 21;
    pub(crate) const ENCODING: u32 = 1 << 22;
    pub(crate) const HAS_FLOWING: u32 = 1 << 23;
    pub(crate) const FLOWING: u32 = 1 << 24;
    pub(crate) const HAS_PAUSED: u32 = 1 << 25;
    pub(crate) const PAUSED: u32 = 1 << 26;
    pub(crate) const DATA_LISTENING: u32 = 1 << 27;
}

/// `WritableState`'s own bits.
pub(crate) mod writable {
    pub(crate) const SYNC: u32 = 1 << 9;
    pub(crate) const FINAL_CALLED: u32 = 1 << 10;
    pub(crate) const NEED_DRAIN: u32 = 1 << 11;
    pub(crate) const ENDING: u32 = 1 << 12;
    pub(crate) const FINISHED: u32 = 1 << 13;
    pub(crate) const DECODE_STRINGS: u32 = 1 << 14;
    pub(crate) const WRITING: u32 = 1 << 15;
    pub(crate) const BUFFER_PROCESSING: u32 = 1 << 16;
    pub(crate) const PREFINISHED: u32 = 1 << 17;
    pub(crate) const ALL_BUFFERS: u32 = 1 << 18;
    pub(crate) const ALL_NOOP: u32 = 1 << 19;
    pub(crate) const ON_FINISHED: u32 = 1 << 20;
    pub(crate) const HAS_WRITABLE: u32 = 1 << 21;
    pub(crate) const WRITABLE: u32 = 1 << 22;
    pub(crate) const CORKED: u32 = 1 << 23;
    pub(crate) const DEFAULT_UTF8_ENCODING: u32 = 1 << 24;
    pub(crate) const WRITE_CB: u32 = 1 << 25;
    pub(crate) const EXPECT_WRITE_CB: u32 = 1 << 26;
    pub(crate) const AFTER_WRITE_TICK_INFO: u32 = 1 << 27;
    pub(crate) const AFTER_WRITE_PENDING: u32 = 1 << 28;
    pub(crate) const BUFFERED: u32 = 1 << 29;
    pub(crate) const ENDED: u32 = 1 << 30;
}

/// The bit field of a state, or `None` when the state has no `kState` (a state shaped by
/// another library).
pub(crate) fn raw_bits(c: &mut Context<'_>, state: RootId) -> Result<Option<u32>, RootedError> {
    let value = get_slot(c, state, Slot::State)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    let number = match c.rooted_value(value).and_then(|value| value.as_number()) {
        Some(number) => number,
        None => c.to_number(value)?,
    };
    Ok(Some(number as i64 as u32))
}

/// The bit field as `state[kState] & mask` reads it.
pub(crate) fn bits(c: &mut Context<'_>, state: RootId) -> Result<u32, RootedError> {
    Ok(raw_bits(c, state)?.unwrap_or_default())
}

pub(crate) fn set_bits(c: &mut Context<'_>, state: RootId, value: u32) -> Result<(), RootedError> {
    let value = c.number(f64::from(value));
    put_slot(c, state, Slot::State, value)
}

/// `state[kState] = (state[kState] | set) & ~clear`; the new field.
pub(crate) fn change(
    c: &mut Context<'_>,
    state: RootId,
    set: u32,
    clear: u32,
) -> Result<u32, RootedError> {
    let value = (bits(c, state)? | set) & !clear;
    set_bits(c, state, value)?;
    Ok(value)
}

pub(crate) fn has(c: &mut Context<'_>, state: RootId, mask: u32) -> Result<bool, RootedError> {
    Ok(bits(c, state)? & mask != 0)
}

/// `new ReadableState(options, stream, isDuplex)`.
pub(crate) fn readable_state(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (options, duplex) = (arg(c, args, 0), arg(c, args, THIRD_ARGUMENT));
    let duplex = c.truthy_rooted(duplex)?;
    let mut field = EMIT_CLOSE | AUTO_DESTROY | CONSTRUCTED | readable::SYNC;
    let object_mode = option(c, options, "objectMode")?;
    let mut objects = c.truthy_rooted(object_mode)?;
    if duplex {
        let readable_objects = option(c, options, "readableObjectMode")?;
        objects |= c.truthy_rooted(readable_objects)?;
    }
    if objects {
        field |= OBJECT_MODE;
    }
    set_bits(c, this, field)?;
    let mark = if c.truthy_rooted(options)? {
        high_water_mark(c, objects, options, "readableHighWaterMark", duplex)?
    } else {
        default_high_water_mark(c, false)
    };
    put_number(c, this, "highWaterMark", mark)?;
    init_queue(c, this, options)?;
    init_encoding(c, this, options)?;
    Ok(c.undefined())
}

fn init_queue(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    let buffer = c.array_rooted(&[])?;
    put(c, this, "buffer", buffer)?;
    put_number(c, this, "bufferIndex", 0.0)?;
    put_number(c, this, "length", 0.0)?;
    let pipes = c.array_rooted(&[])?;
    put(c, this, "pipes", pipes)?;
    clear_disabled(c, this, options)?;
    Ok(())
}

fn init_encoding(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    match default_encoding(c, options)? {
        None => {
            change(c, this, readable::DEFAULT_UTF8_ENCODING, 0)?;
        }
        Some(encoding) => {
            put_slot(c, this, Slot::DefaultEncodingValue, encoding)?;
        }
    }
    let null = c.null();
    put(c, this, "awaitDrainWriters", null)?;
    let encoding = option(c, options, "encoding")?;
    if c.truthy_rooted(encoding)? {
        let decoder = string_decoder(c, encoding)?;
        put_slot(c, this, Slot::DecoderValue, decoder)?;
        put_slot(c, this, Slot::EncodingValue, encoding)?;
        change(c, this, readable::DECODER | readable::ENCODING, 0)?;
    }
    Ok(())
}

/// `new WritableState(options, stream, isDuplex)`.
pub(crate) fn writable_state(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (options, stream, duplex) =
        (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARGUMENT));
    let duplex = c.truthy_rooted(duplex)?;
    let objects = writable_flags(c, this, options, duplex)?;
    writable_options(c, this, options, objects, duplex)?;
    put_number(c, this, "length", 0.0)?;
    put_number(c, this, "corked", 0.0)?;
    let onwrite = closure(
        c,
        crate::host::shared_vm::operation!("streamOnWrite"),
        "bound onwrite",
        &[stream],
    )?;
    put(c, this, "onwrite", onwrite)?;
    put_number(c, this, "writelen", 0.0)?;
    reset_buffer(c, this)?;
    put_number(c, this, "pendingcb", 0.0)?;
    Ok(c.undefined())
}

/// The initial bit field of a `WritableState`, object mode included; returns whether the
/// state is in object mode.
fn writable_flags(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    duplex: bool,
) -> Result<bool, RootedError> {
    let mut field = writable::SYNC | CONSTRUCTED | EMIT_CLOSE | AUTO_DESTROY;
    let object_mode = option(c, options, "objectMode")?;
    let mut objects = c.truthy_rooted(object_mode)?;
    if duplex {
        let writable_objects = option(c, options, "writableObjectMode")?;
        objects |= c.truthy_rooted(writable_objects)?;
    }
    if objects {
        field |= OBJECT_MODE;
    }
    set_bits(c, this, field)?;
    Ok(objects)
}

/// The options a `WritableState` reads: its high water mark, `decodeStrings`, the disabled
/// flags, and `defaultEncoding`.
fn writable_options(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    objects: bool,
    duplex: bool,
) -> Result<(), RootedError> {
    let mark = if c.truthy_rooted(options)? {
        high_water_mark(c, objects, options, "writableHighWaterMark", duplex)?
    } else {
        default_high_water_mark(c, false)
    };
    put_number(c, this, "highWaterMark", mark)?;
    let decode = option(c, options, "decodeStrings")?;
    let no = c.boolean(false);
    if !c.strict_equal_rooted(decode, no)? {
        change(c, this, writable::DECODE_STRINGS, 0)?;
    }
    clear_disabled(c, this, options)?;
    match default_encoding(c, options)? {
        None => {
            change(c, this, writable::DEFAULT_UTF8_ENCODING, 0)?;
        }
        Some(encoding) => {
            change(c, this, 0, writable::DEFAULT_UTF8_ENCODING)?;
            put_slot(c, this, Slot::DefaultEncodingValue, encoding)?;
        }
    }
    Ok(())
}

/// `getHighWaterMark(state, options, duplexKey, isDuplex)`, as the state module exports it.
pub(crate) fn get_high_water_mark(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (state, options, key, duplex) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    let object_mode_value = get(c, state, "objectMode")?;
    let object_mode = c.truthy_rooted(object_mode_value)?;
    let key = c.to_string(key)?;
    let duplex = c.truthy_rooted(duplex)?;
    let mark = high_water_mark(c, object_mode, options, &key, duplex)?;
    Ok(c.number(mark))
}

/// `resetBuffer(state)`.
pub(crate) fn reset_buffer(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let null = c.null();
    put_slot(c, state, Slot::BufferedValue, null)?;
    put_number(c, state, "bufferedIndex", 0.0)?;
    change(
        c,
        state,
        writable::ALL_BUFFERS | writable::ALL_NOOP,
        writable::BUFFERED,
    )?;
    Ok(())
}

/// `WritableState.prototype.getBuffer()`.
pub(crate) fn get_buffer(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if !has(c, this, writable::BUFFERED)? {
        return c.array_rooted(&[]);
    }
    let buffered = get(c, this, "buffered")?;
    let index = get(c, this, "bufferedIndex")?;
    call_method(c, buffered, "slice", &[index])
}

/// How much of a state's buffer a chunk takes: one object, or its length.
pub(crate) fn chunk_size(
    c: &mut Context<'_>,
    state: RootId,
    chunk: RootId,
) -> Result<f64, RootedError> {
    if has(c, state, OBJECT_MODE)? {
        Ok(1.0)
    } else {
        super::number(c, chunk, "length")
    }
}

/// A new state of `class` for `stream`.
pub(crate) fn create(
    c: &mut Context<'_>,
    class: Class,
    options: RootId,
    stream: RootId,
    duplex: bool,
) -> Outcome {
    let constructor = intrinsic(c, |i| i.class(class))?;
    let duplex = c.boolean(duplex);
    c.construct_rooted(constructor, constructor, &[options, stream, duplex])
}
