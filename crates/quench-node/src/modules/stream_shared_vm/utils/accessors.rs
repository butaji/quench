//! The readable and writable accessors on the stream prototypes: their table, the getters
//! and setters that answer them.

use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    install_members, Accessor as AccessorMember, AccessorName, Attrs, Key as MemberKey, Member,
    MethodData,
};
use std::ops::Range;

/// Answers an accessor for the stream `this`.
type Getter = fn(&mut Context<'_>, RootId) -> Outcome;

/// Stores `value` for the stream whose readable state is `r` and writable state `state`.
type Setter = fn(&mut Context<'_>, RootId, RootId, RootId) -> Result<(), RootedError>;

/// `(name, getter, setter when the accessor has one)`.
type AccessorRow = (&'static str, Getter, Option<Setter>);

/// Every accessor, in the order of their indices: the readable ones, the writable ones, then
/// the duplex's.
const ACCESSORS: [AccessorRow; 27] = [
    ("readable", readable_flag, Some(set_readable)),
    (
        "readableDidRead",
        |c, this| readable_raw(c, this, "dataEmitted"),
        None,
    ),
    ("readableAborted", readable_aborted, None),
    (
        "readableHighWaterMark",
        |c, this| readable_raw(c, this, "highWaterMark"),
        None,
    ),
    (
        "readableBuffer",
        |c, this| readable_optional(c, this, "buffer"),
        None,
    ),
    (
        "readableFlowing",
        |c, this| readable_raw(c, this, "flowing"),
        Some(set_readable_flowing),
    ),
    (
        "readableLength",
        |c, this| readable_raw(c, this, "length"),
        None,
    ),
    (
        "readableObjectMode",
        |c, this| readable_member(c, this, "objectMode", Absent::False),
        None,
    ),
    (
        "readableEncoding",
        |c, this| readable_member(c, this, "encoding", Absent::Null),
        None,
    ),
    (
        "errored",
        |c, this| readable_member(c, this, "errored", Absent::Null),
        None,
    ),
    (
        "closed",
        |c, this| readable_member(c, this, "closed", Absent::False),
        None,
    ),
    (
        "destroyed",
        |c, this| readable_member(c, this, "destroyed", Absent::False),
        Some(set_readable_destroyed),
    ),
    (
        "readableEnded",
        |c, this| readable_member(c, this, "endEmitted", Absent::False),
        None,
    ),
    (
        "closed",
        |c, this| writable_bit(c, this, state::CLOSED),
        None,
    ),
    (
        "destroyed",
        |c, this| writable_bit(c, this, state::DESTROYED),
        Some(set_writable_destroyed),
    ),
    ("writable", writable_writable, Some(set_writable)),
    (
        "writableFinished",
        |c, this| writable_bit(c, this, w::FINISHED),
        None,
    ),
    (
        "writableObjectMode",
        |c, this| writable_bit(c, this, state::OBJECT_MODE),
        None,
    ),
    ("writableBuffer", writable_buffer, None),
    (
        "writableEnded",
        |c, this| writable_bit(c, this, w::ENDING),
        None,
    ),
    ("writableNeedDrain", writable_need_drain, None),
    (
        "writableHighWaterMark",
        |c, this| writable_optional(c, this, "highWaterMark"),
        None,
    ),
    (
        "writableCorked",
        |c, this| writable_member(c, this, "corked", Absent::Zero),
        None,
    ),
    (
        "writableLength",
        |c, this| writable_optional(c, this, "length"),
        None,
    ),
    (
        "errored",
        |c, this| writable_member(c, this, "errored", Absent::Null),
        None,
    ),
    ("writableAborted", writable_aborted, None),
    ("destroyed", duplex_destroyed, Some(set_duplex_destroyed)),
];

/// The readable accessors, the writable ones and the duplex's, as ranges of `ACCESSORS`.
pub(crate) const READABLE_ACCESSORS: Range<usize> = 0..13;
pub(crate) const WRITABLE_ACCESSORS: Range<usize> = 13..26;
pub(crate) const DUPLEX_ACCESSORS: Range<usize> = 26..27;

pub(crate) fn define_stream_accessors(
    c: &mut Context<'_>,
    prototype: RootId,
    rows: Range<usize>,
) -> Result<(), RootedError> {
    for index in rows {
        let (name, _, set) = ACCESSORS[index];
        let key = c.string_rooted(name);
        let data = index as f64;
        let members = [Member::Accessor(AccessorMember {
            key: MemberKey::Rooted(key),
            getter: marked_operation!("streamAccessorGet"),
            setter: set
                .is_some()
                .then(|| marked_operation!("streamAccessorSet")),
            getter_data: MethodData::Index(data),
            setter_data: MethodData::Index(data),
            naming: AccessorName::Bare,
        })];
        install_members(c, prototype, &members, Attrs::of(&[]), &[])?;
    }
    Ok(())
}

fn accessor_row(c: &mut Context<'_>) -> Result<AccessorRow, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    Ok(ACCESSORS[index])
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

/// `this._readableState[name]`.
fn readable_raw(c: &mut Context<'_>, this: RootId, name: &str) -> Outcome {
    let r = get(c, this, "_readableState")?;
    get(c, r, name)
}

/// `this._readableState?.[name]`.
fn readable_optional(c: &mut Context<'_>, this: RootId, name: &str) -> Outcome {
    let r = get(c, this, "_readableState")?;
    optional(c, r, name)
}

/// `this._readableState`'s member `name`, or `absent` when there is no readable state.
fn readable_member(c: &mut Context<'_>, this: RootId, name: &str, absent: Absent) -> Outcome {
    let r = get(c, this, "_readableState")?;
    state_member(c, r, name, absent)
}

/// `this._writableState?.[name]`.
fn writable_optional(c: &mut Context<'_>, this: RootId, name: &str) -> Outcome {
    let state = get(c, this, "_writableState")?;
    optional(c, state, name)
}

/// `this._writableState`'s member `name`, or `absent` when there is no writable state.
fn writable_member(c: &mut Context<'_>, this: RootId, name: &str, absent: Absent) -> Outcome {
    let state = get(c, this, "_writableState")?;
    state_member(c, state, name, absent)
}

/// `Readable.prototype.readable`: a readable state that is not destroyed, errored or ended.
fn readable_flag(c: &mut Context<'_>, this: RootId) -> Outcome {
    let r = get(c, this, "_readableState")?;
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
fn readable_aborted(c: &mut Context<'_>, this: RootId) -> Outcome {
    let r = get(c, this, "_readableState")?;
    let no = c.boolean(false);
    let flag = get(c, r, "readable")?;
    let aborted = !c.strict_equal_rooted(flag, no)?
        && (truthy_member(c, r, "destroyed")? || truthy_member(c, r, "errored")?)
        && !truthy_member(c, r, "endEmitted")?;
    Ok(c.boolean(aborted))
}

/// Whether the writable state, when there is one, satisfies `test` on its bits.
fn writable_bits_where(
    c: &mut Context<'_>,
    state: RootId,
    test: impl Fn(u32) -> bool,
) -> Result<bool, RootedError> {
    Ok(c.truthy_rooted(state)? && test(bits(c, state)?))
}

fn writable_bit(c: &mut Context<'_>, this: RootId, mask: u32) -> Outcome {
    let state = get(c, this, "_writableState")?;
    let set = writable_bits_where(c, state, |field| field & mask != 0)?;
    Ok(c.boolean(set))
}

fn writable_need_drain(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = get(c, this, "_writableState")?;
    let set = writable_bits_where(c, state, |field| {
        field & (state::DESTROYED | w::ENDING | w::NEED_DRAIN) == w::NEED_DRAIN
    })?;
    Ok(c.boolean(set))
}

/// `Writable.prototype.writable`: a writable state that is not ending, ended, destroyed or errored.
fn writable_writable(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = get(c, this, "_writableState")?;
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

/// `Writable.prototype.writableBuffer`: the state's `getBuffer()`, or the absent state itself.
fn writable_buffer(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = get(c, this, "_writableState")?;
    if c.truthy_rooted(state)? {
        call_method(c, state, "getBuffer", &[])
    } else {
        Ok(state)
    }
}

/// `Writable.prototype.writableAborted`.
fn writable_aborted(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = get(c, this, "_writableState")?;
    let field = bits(c, state)?;
    let aborted = field & (w::HAS_WRITABLE | w::WRITABLE) != w::HAS_WRITABLE
        && field & (state::DESTROYED | state::ERRORED) != 0
        && field & w::FINISHED == 0;
    Ok(c.boolean(aborted))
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

/// `Readable.prototype.readable = value`, while there is a readable state.
fn set_readable(
    c: &mut Context<'_>,
    r: RootId,
    _: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(r)? {
        let flag = c.truthy_rooted(value)?;
        put_bool(c, r, "readable", flag)?;
    }
    Ok(())
}

fn set_readable_flowing(
    c: &mut Context<'_>,
    r: RootId,
    _: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(r)? {
        put(c, r, "flowing", value)?;
    }
    Ok(())
}

fn set_readable_destroyed(
    c: &mut Context<'_>,
    r: RootId,
    _: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(r)? {
        put(c, r, "destroyed", value)?;
    }
    Ok(())
}

/// `Writable.prototype.destroyed = value`: sets or clears the state's `DESTROYED` bit.
fn set_writable_destroyed(
    c: &mut Context<'_>,
    _: RootId,
    state: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(state)? {
        if c.truthy_rooted(value)? {
            change(c, state, state::DESTROYED, 0)?;
        } else {
            change(c, state, 0, state::DESTROYED)?;
        }
    }
    Ok(())
}

fn set_writable(
    c: &mut Context<'_>,
    _: RootId,
    state: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(state)? {
        let flag = c.truthy_rooted(value)?;
        put_bool(c, state, "writable", flag)?;
    }
    Ok(())
}

/// `Duplex.prototype.destroyed = value`: both sides take it.
fn set_duplex_destroyed(
    c: &mut Context<'_>,
    r: RootId,
    state: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(r)? && c.truthy_rooted(state)? {
        put(c, r, "destroyed", value)?;
        put(c, state, "destroyed", value)?;
    }
    Ok(())
}

pub(crate) fn accessor_get(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (_, read, _) = accessor_row(c)?;
    read(c, this)
}

pub(crate) fn accessor_set(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (_, _, set) = accessor_row(c)?;
    let value = arg(c, args, 0);
    let r = get(c, this, "_readableState")?;
    let state = get(c, this, "_writableState")?;
    if let Some(set) = set {
        set(c, r, state, value)?;
    }
    Ok(c.undefined())
}
