//! The readable and writable accessors on the stream prototypes: their table, the getters
//! and setters that answer them.

use super::*;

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
        let data = c.number(accessor as usize as f64);
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("streamAccessorGet"),
            "get",
            data,
        )?;
        let setter = if settable {
            Some(c.host_function_named_with_data(
                crate::host::shared_vm::operation!("streamAccessorSet"),
                "set",
                data,
            )?)
        } else {
            None
        };
        define_accessor(c, prototype, name, getter, setter)?;
    }
    Ok(())
}

fn accessor(c: &mut Context<'_>) -> Result<Accessor, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    Ok(ACCESSORS[index].1)
}

