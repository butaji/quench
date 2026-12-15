//! The readable and writable accessors on the stream prototypes: their table, the getters
//! and setters that answer them.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Accessor as AccessorMember, AccessorName, Attrs, Key as MemberKey, Member,
    MethodData,
};

/// A readable or writable accessor on a stream prototype.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Accessor {
    Readable,
    ReadableDidRead,
    ReadableAborted,
    ReadableHighWaterMark,
    ReadableBuffer,
    ReadableFlowing,
    ReadableLength,
    ReadableObjectMode,
    ReadableEncoding,
    ReadableErrored,
    ReadableClosed,
    ReadableDestroyed,
    ReadableEnded,
    WritableClosed,
    WritableDestroyed,
    Writable,
    WritableFinished,
    WritableObjectMode,
    WritableBuffer,
    WritableEnded,
    WritableNeedDrain,
    WritableHighWaterMark,
    WritableCorked,
    WritableLength,
    WritableErrored,
    WritableAborted,
    DuplexDestroyed,
}

/// `(name, accessor, whether it has a setter)`.
type AccessorRow = (&'static str, Accessor, bool);

/// Every accessor, in discriminant order: the readable ones, the writable ones, then the
/// duplex's.
const ACCESSORS: [AccessorRow; 27] = [
    ("readable", Accessor::Readable, true),
    ("readableDidRead", Accessor::ReadableDidRead, false),
    ("readableAborted", Accessor::ReadableAborted, false),
    (
        "readableHighWaterMark",
        Accessor::ReadableHighWaterMark,
        false,
    ),
    ("readableBuffer", Accessor::ReadableBuffer, false),
    ("readableFlowing", Accessor::ReadableFlowing, true),
    ("readableLength", Accessor::ReadableLength, false),
    ("readableObjectMode", Accessor::ReadableObjectMode, false),
    ("readableEncoding", Accessor::ReadableEncoding, false),
    ("errored", Accessor::ReadableErrored, false),
    ("closed", Accessor::ReadableClosed, false),
    ("destroyed", Accessor::ReadableDestroyed, true),
    ("readableEnded", Accessor::ReadableEnded, false),
    ("closed", Accessor::WritableClosed, false),
    ("destroyed", Accessor::WritableDestroyed, true),
    ("writable", Accessor::Writable, true),
    ("writableFinished", Accessor::WritableFinished, false),
    ("writableObjectMode", Accessor::WritableObjectMode, false),
    ("writableBuffer", Accessor::WritableBuffer, false),
    ("writableEnded", Accessor::WritableEnded, false),
    ("writableNeedDrain", Accessor::WritableNeedDrain, false),
    (
        "writableHighWaterMark",
        Accessor::WritableHighWaterMark,
        false,
    ),
    ("writableCorked", Accessor::WritableCorked, false),
    ("writableLength", Accessor::WritableLength, false),
    ("errored", Accessor::WritableErrored, false),
    ("writableAborted", Accessor::WritableAborted, false),
    ("destroyed", Accessor::DuplexDestroyed, true),
];

const _: () = {
    let mut index = 0;
    while index < ACCESSORS.len() {
        assert!(ACCESSORS[index].1 as usize == index);
        index += 1;
    }
};

pub(crate) const READABLE_ACCESSORS: &[AccessorRow] =
    ACCESSORS.split_at(Accessor::WritableClosed as usize).0;
pub(crate) const WRITABLE_ACCESSORS: &[AccessorRow] = ACCESSORS
    .split_at(Accessor::DuplexDestroyed as usize)
    .0
    .split_at(Accessor::WritableClosed as usize)
    .1;
pub(crate) const DUPLEX_ACCESSORS: &[AccessorRow] =
    ACCESSORS.split_at(Accessor::DuplexDestroyed as usize).1;

pub(crate) fn define_stream_accessors(
    c: &mut Context<'_>,
    prototype: RootId,
    rows: &[AccessorRow],
) -> Result<(), RootedError> {
    for &(name, accessor, settable) in rows {
        let key = c.string_rooted(name);
        let index = accessor as usize as f64;
        let members = [Member::Accessor(AccessorMember {
            key: MemberKey::Rooted(key),
            getter: crate::host::shared_vm::marked_operation!("streamAccessorGet"),
            setter: settable
                .then(|| crate::host::shared_vm::marked_operation!("streamAccessorSet")),
            getter_data: MethodData::Index(index),
            setter_data: MethodData::Index(index),
            naming: AccessorName::Bare,
        })];
        install_members(c, prototype, &members, Attrs::of(&[]), &[])?;
    }
    Ok(())
}

fn accessor(c: &mut Context<'_>) -> Result<Accessor, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    Ok(ACCESSORS[index].1)
}

/// What a state-member accessor reports when there is no state object.
#[derive(Clone, Copy)]
enum Absent {
    False,
    Null,
    Zero,
}

fn absent_value(c: &mut Context<'_>, absent: Absent) -> RootId {
    match absent {
        Absent::False => c.boolean(false),
        Absent::Null => c.null(),
        Absent::Zero => c.number(0.0),
    }
}

/// `state ? state[name] : absent`.
fn state_member(c: &mut Context<'_>, state: RootId, name: &str, absent: Absent) -> Outcome {
    if c.truthy_rooted(state)? {
        get(c, state, name)
    } else {
        Ok(absent_value(c, absent))
    }
}

/// `Readable.prototype.readable`: a readable state that is not destroyed, errored or ended.
fn readable_flag(c: &mut Context<'_>, r: RootId) -> Outcome {
    let no = c.boolean(false);
    let readable = if c.truthy_rooted(r)? {
        let flag = get(c, r, "readable")?;
        !c.strict_equal_rooted(flag, no)?
            && !truthy_member(c, r, "destroyed")?
            && !truthy_member(c, r, "errorEmitted")?
            && !truthy_member(c, r, "endEmitted")?
    } else {
        false
    };
    Ok(c.boolean(readable))
}

/// `Readable.prototype.readableAborted`.
fn readable_aborted(c: &mut Context<'_>, r: RootId) -> Outcome {
    let no = c.boolean(false);
    let flag = get(c, r, "readable")?;
    let aborted = !c.strict_equal_rooted(flag, no)?
        && (truthy_member(c, r, "destroyed")? || truthy_member(c, r, "errored")?)
        && !truthy_member(c, r, "endEmitted")?;
    Ok(c.boolean(aborted))
}

/// The readable accessors that read the readable state's own fields.
fn readable_get(c: &mut Context<'_>, accessor: Accessor, this: RootId) -> Outcome {
    let r = get(c, this, "_readableState")?;
    match accessor {
        Accessor::Readable => readable_flag(c, r),
        Accessor::ReadableAborted => readable_aborted(c, r),
        Accessor::ReadableDidRead => get(c, r, "dataEmitted"),
        Accessor::ReadableHighWaterMark => get(c, r, "highWaterMark"),
        Accessor::ReadableBuffer => optional(c, r, "buffer"),
        Accessor::ReadableFlowing => get(c, r, "flowing"),
        Accessor::ReadableLength
        | Accessor::ReadableObjectMode
        | Accessor::ReadableEncoding
        | Accessor::ReadableErrored
        | Accessor::ReadableClosed
        | Accessor::ReadableDestroyed
        | Accessor::ReadableEnded
        | Accessor::WritableClosed
        | Accessor::WritableDestroyed
        | Accessor::Writable
        | Accessor::WritableFinished
        | Accessor::WritableObjectMode
        | Accessor::WritableBuffer
        | Accessor::WritableEnded
        | Accessor::WritableNeedDrain
        | Accessor::WritableHighWaterMark
        | Accessor::WritableCorked
        | Accessor::WritableLength
        | Accessor::WritableErrored
        | Accessor::WritableAborted
        | Accessor::DuplexDestroyed => get(c, r, "length"),
    }
}

/// The readable accessors that read a member of the readable state, or its absent value.
fn readable_state_get(c: &mut Context<'_>, accessor: Accessor, this: RootId) -> Outcome {
    let r = get(c, this, "_readableState")?;
    match accessor {
        Accessor::ReadableObjectMode => state_member(c, r, "objectMode", Absent::False),
        Accessor::ReadableEncoding => state_member(c, r, "encoding", Absent::Null),
        Accessor::ReadableErrored => state_member(c, r, "errored", Absent::Null),
        Accessor::ReadableClosed => state_member(c, r, "closed", Absent::False),
        Accessor::ReadableDestroyed => state_member(c, r, "destroyed", Absent::False),
        Accessor::Readable
        | Accessor::ReadableDidRead
        | Accessor::ReadableAborted
        | Accessor::ReadableHighWaterMark
        | Accessor::ReadableBuffer
        | Accessor::ReadableFlowing
        | Accessor::ReadableLength
        | Accessor::ReadableEnded
        | Accessor::WritableClosed
        | Accessor::WritableDestroyed
        | Accessor::Writable
        | Accessor::WritableFinished
        | Accessor::WritableObjectMode
        | Accessor::WritableBuffer
        | Accessor::WritableEnded
        | Accessor::WritableNeedDrain
        | Accessor::WritableHighWaterMark
        | Accessor::WritableCorked
        | Accessor::WritableLength
        | Accessor::WritableErrored
        | Accessor::WritableAborted
        | Accessor::DuplexDestroyed => state_member(c, r, "endEmitted", Absent::False),
    }
}

/// Whether the writable state, when there is one, satisfies `test` on its bits.
fn writable_bits_where(
    c: &mut Context<'_>,
    state: RootId,
    test: impl Fn(u32) -> bool,
) -> Result<bool, RootedError> {
    Ok(c.truthy_rooted(state)? && test(bits(c, state)?))
}

fn writable_bit(c: &mut Context<'_>, state: RootId, mask: u32) -> Outcome {
    let set = writable_bits_where(c, state, |field| field & mask != 0)?;
    Ok(c.boolean(set))
}

fn writable_need_drain(c: &mut Context<'_>, state: RootId) -> Outcome {
    let set = writable_bits_where(c, state, |field| {
        field & (state::DESTROYED | w::ENDING | w::NEED_DRAIN) == w::NEED_DRAIN
    })?;
    Ok(c.boolean(set))
}

/// `Writable.prototype.writable`: a writable state that is not ending, ended, destroyed or errored.
fn writable_writable(c: &mut Context<'_>, state: RootId) -> Outcome {
    let no = c.boolean(false);
    let writable = if c.truthy_rooted(state)? {
        let flag = get(c, state, "writable")?;
        !c.strict_equal_rooted(flag, no)?
            && bits(c, state)? & (w::ENDING | w::ENDED | state::DESTROYED | state::ERRORED) == 0
    } else {
        false
    };
    Ok(c.boolean(writable))
}

/// The writable accessors that answer with a flag of the writable state.
fn writable_flag_get(c: &mut Context<'_>, accessor: Accessor, this: RootId) -> Outcome {
    let state = get(c, this, "_writableState")?;
    match accessor {
        Accessor::WritableClosed => writable_bit(c, state, state::CLOSED),
        Accessor::WritableDestroyed => writable_bit(c, state, state::DESTROYED),
        Accessor::WritableFinished => writable_bit(c, state, w::FINISHED),
        Accessor::WritableObjectMode => writable_bit(c, state, state::OBJECT_MODE),
        Accessor::WritableEnded => writable_bit(c, state, w::ENDING),
        Accessor::WritableNeedDrain => writable_need_drain(c, state),
        Accessor::Readable
        | Accessor::ReadableDidRead
        | Accessor::ReadableAborted
        | Accessor::ReadableHighWaterMark
        | Accessor::ReadableBuffer
        | Accessor::ReadableFlowing
        | Accessor::ReadableLength
        | Accessor::ReadableObjectMode
        | Accessor::ReadableEncoding
        | Accessor::ReadableErrored
        | Accessor::ReadableClosed
        | Accessor::ReadableDestroyed
        | Accessor::ReadableEnded
        | Accessor::Writable
        | Accessor::WritableBuffer
        | Accessor::WritableHighWaterMark
        | Accessor::WritableCorked
        | Accessor::WritableLength
        | Accessor::WritableErrored
        | Accessor::WritableAborted
        | Accessor::DuplexDestroyed => writable_writable(c, state),
    }
}

/// `Writable.prototype.writableBuffer`: the state's `getBuffer()`, or the absent state itself.
fn writable_buffer(c: &mut Context<'_>, state: RootId) -> Outcome {
    if c.truthy_rooted(state)? {
        call_method(c, state, "getBuffer", &[])
    } else {
        Ok(state)
    }
}

/// `Writable.prototype.writableAborted`.
fn writable_aborted(c: &mut Context<'_>, state: RootId) -> Outcome {
    let field = bits(c, state)?;
    let aborted = field & (w::HAS_WRITABLE | w::WRITABLE) != w::HAS_WRITABLE
        && field & (state::DESTROYED | state::ERRORED) != 0
        && field & w::FINISHED == 0;
    Ok(c.boolean(aborted))
}

/// The writable accessors that read a member of the writable state.
fn writable_member_get(c: &mut Context<'_>, accessor: Accessor, this: RootId) -> Outcome {
    let state = get(c, this, "_writableState")?;
    match accessor {
        Accessor::WritableBuffer => writable_buffer(c, state),
        Accessor::WritableHighWaterMark => optional(c, state, "highWaterMark"),
        Accessor::WritableCorked => state_member(c, state, "corked", Absent::Zero),
        Accessor::WritableLength => optional(c, state, "length"),
        Accessor::WritableErrored => state_member(c, state, "errored", Absent::Null),
        Accessor::Readable
        | Accessor::ReadableDidRead
        | Accessor::ReadableAborted
        | Accessor::ReadableHighWaterMark
        | Accessor::ReadableBuffer
        | Accessor::ReadableFlowing
        | Accessor::ReadableLength
        | Accessor::ReadableObjectMode
        | Accessor::ReadableEncoding
        | Accessor::ReadableErrored
        | Accessor::ReadableClosed
        | Accessor::ReadableDestroyed
        | Accessor::ReadableEnded
        | Accessor::WritableClosed
        | Accessor::WritableDestroyed
        | Accessor::Writable
        | Accessor::WritableFinished
        | Accessor::WritableObjectMode
        | Accessor::WritableEnded
        | Accessor::WritableNeedDrain
        | Accessor::WritableAborted
        | Accessor::DuplexDestroyed => writable_aborted(c, state),
    }
}

/// `Duplex.prototype.destroyed`: the readable side's, once that side reports it.
fn duplex_destroyed(c: &mut Context<'_>, this: RootId) -> Outcome {
    let r = get(c, this, "_readableState")?;
    let state = get(c, this, "_writableState")?;
    if is_undefined(c, r) || is_undefined(c, state) {
        return Ok(c.boolean(false));
    }
    let readable_destroyed = get(c, r, "destroyed")?;
    if c.truthy_rooted(readable_destroyed)? {
        get(c, state, "destroyed")
    } else {
        Ok(readable_destroyed)
    }
}

pub(crate) fn accessor_get(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let accessor = accessor(c)?;
    match accessor {
        Accessor::Readable
        | Accessor::ReadableDidRead
        | Accessor::ReadableAborted
        | Accessor::ReadableHighWaterMark
        | Accessor::ReadableBuffer
        | Accessor::ReadableFlowing
        | Accessor::ReadableLength => readable_get(c, accessor, this),
        Accessor::ReadableObjectMode
        | Accessor::ReadableEncoding
        | Accessor::ReadableErrored
        | Accessor::ReadableClosed
        | Accessor::ReadableDestroyed
        | Accessor::ReadableEnded => readable_state_get(c, accessor, this),
        Accessor::WritableClosed
        | Accessor::WritableDestroyed
        | Accessor::Writable
        | Accessor::WritableFinished
        | Accessor::WritableObjectMode
        | Accessor::WritableEnded
        | Accessor::WritableNeedDrain => writable_flag_get(c, accessor, this),
        Accessor::WritableBuffer
        | Accessor::WritableHighWaterMark
        | Accessor::WritableCorked
        | Accessor::WritableLength
        | Accessor::WritableErrored
        | Accessor::WritableAborted => writable_member_get(c, accessor, this),
        Accessor::DuplexDestroyed => duplex_destroyed(c, this),
    }
}

pub(crate) fn accessor_set(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let accessor = accessor(c)?;
    let value = arg(c, args, 0);
    let r = get(c, this, "_readableState")?;
    let state = get(c, this, "_writableState")?;
    match accessor {
        Accessor::Readable if c.truthy_rooted(r)? => {
            let flag = c.truthy_rooted(value)?;
            put_bool(c, r, "readable", flag)?;
        }
        Accessor::ReadableFlowing if c.truthy_rooted(r)? => put(c, r, "flowing", value)?,
        Accessor::ReadableDestroyed if c.truthy_rooted(r)? => put(c, r, "destroyed", value)?,
        Accessor::WritableDestroyed if c.truthy_rooted(state)? => {
            if c.truthy_rooted(value)? {
                change(c, state, state::DESTROYED, 0)?
            } else {
                change(c, state, 0, state::DESTROYED)?
            };
        }
        Accessor::Writable if c.truthy_rooted(state)? => {
            let flag = c.truthy_rooted(value)?;
            put_bool(c, state, "writable", flag)?;
        }
        Accessor::DuplexDestroyed if c.truthy_rooted(r)? && c.truthy_rooted(state)? => {
            put(c, r, "destroyed", value)?;
            put(c, state, "destroyed", value)?;
        }
        Accessor::Readable
        | Accessor::ReadableDidRead
        | Accessor::ReadableAborted
        | Accessor::ReadableHighWaterMark
        | Accessor::ReadableBuffer
        | Accessor::ReadableFlowing
        | Accessor::ReadableLength
        | Accessor::ReadableObjectMode
        | Accessor::ReadableEncoding
        | Accessor::ReadableErrored
        | Accessor::ReadableClosed
        | Accessor::ReadableDestroyed
        | Accessor::ReadableEnded
        | Accessor::WritableClosed
        | Accessor::WritableDestroyed
        | Accessor::Writable
        | Accessor::WritableFinished
        | Accessor::WritableObjectMode
        | Accessor::WritableBuffer
        | Accessor::WritableEnded
        | Accessor::WritableNeedDrain
        | Accessor::WritableHighWaterMark
        | Accessor::WritableCorked
        | Accessor::WritableLength
        | Accessor::WritableErrored
        | Accessor::WritableAborted
        | Accessor::DuplexDestroyed => {}
    }
    Ok(c.undefined())
}
