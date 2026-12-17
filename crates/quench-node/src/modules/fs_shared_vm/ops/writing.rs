//! The `write` operation: the bytes of a view or of a string, and the position they land at.

use super::transfer::{encode_string, number_or, write_bytes};
use super::*;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// `validateOffsetLengthWrite(offset, length, byteLength)`.
fn offset_length_write(
    c: &mut Context<'_>,
    offset: f64,
    length: f64,
    capacity: usize,
) -> Result<(), RootedError> {
    if offset > capacity as f64 {
        let value = c.number(offset);
        return Err(out_of_range(
            c,
            "offset",
            &format!("<= {capacity}"),
            value,
            Decoration::Shown,
        ));
    }
    let value = c.number(length);
    if length > capacity as f64 - offset {
        return Err(out_of_range(
            c,
            "length",
            &format!("<= {}", capacity as f64 - offset),
            value,
            Decoration::Shown,
        ));
    }
    if length < 0.0 {
        return Err(out_of_range(c, "length", ">= 0", value, Decoration::Shown));
    }
    Ok(())
}

/// `write(fd, view, offset, length, position)`, `write(fd, view, options)` and
/// `write(fd, string, position, encoding)`: the bytes written, and the position they land at.
pub(super) fn write(c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Call {
    let fd = args::fd(c, args[0])?;
    let data = args[1];
    let (bytes, position) = if args::is_view(c, data)? {
        view_payload(c, data, args, flavor)?
    } else {
        string_payload(c, data, args)?
    };
    let written = write_bytes(c, fd, &bytes, position);
    Ok(
        failure::check(c, written, Syscall::bare("write")).map(|count| Reply::Transfer {
            count,
            data,
            kind: Transfer::Write,
        }),
    )
}

/// The bytes a write of a view transfers, and their position: the window the arguments or the
/// options object name, checked against the view.
fn view_payload(
    c: &mut Context<'_>,
    data: RootId,
    args: &[RootId],
    flavor: Flavor,
) -> Result<(Vec<u8>, Option<u64>), RootedError> {
    let capacity = args::byte_length(c, data)?;
    let (offset, length, position) = view_window(c, args)?;
    // `writeSync` ignores an offset that is not a number; the asynchronous writes
    // validate any offset given.
    let offset = match number_or(c, offset) {
        _ if flavor != Flavor::Sync && !is_nullish(c, offset) => {
            args::integer(c, offset, "offset", 0.0, args::MAX_SAFE_INTEGER)?
        }
        Some(number) if flavor == Flavor::Sync => number,
        _ => 0.0,
    };
    let length = number_or(c, length).unwrap_or(capacity as f64 - offset);
    offset_length_write(c, offset, length, capacity)?;
    let position = if number_or(c, position).is_some() {
        super::transfer::position(c, position, length)?
    } else {
        None
    };
    let bytes = c
        .with_view_bytes_rooted(data, |bytes| {
            bytes[offset as usize..(offset + length) as usize].to_vec()
        })
        .unwrap_or_default();
    Ok((bytes, position))
}

/// The `offset`, `length` and `position` of a view write: the arguments after the view, or the
/// fields of the options object given in their place.
fn view_window(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId, RootId), RootedError> {
    let (offset, length, position) = (args[THIRD], args[FOURTH], args[FIFTH]);
    if !(c.is_object_rooted(offset)? || c.rooted_value(offset).is_some_and(|value| value.is_null()))
    {
        return Ok((offset, length, position));
    }
    if is_nullish(c, offset) {
        let undefined = c.undefined();
        return Ok((undefined, undefined, undefined));
    }
    Ok((
        get(c, offset, "offset")?,
        get(c, offset, "length")?,
        get(c, offset, "position")?,
    ))
}

/// The bytes of a string write, encoded under the encoding argument, and the position they land
/// at.
fn string_payload(
    c: &mut Context<'_>,
    data: RootId,
    args: &[RootId],
) -> Result<(Vec<u8>, Option<u64>), RootedError> {
    if c.string_text(data)?.is_none() {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                data,
                "buffer",
                "of type string or an instance of Buffer, TypedArray, or DataView",
            )?,
        );
    }
    let (position, encoding) = (args[THIRD], args[FOURTH]);
    let bytes = encode_string(c, data, encoding)?;
    let position = if number_or(c, position).is_some() {
        super::transfer::position(c, position, bytes.len() as f64)?
    } else {
        None
    };
    Ok((bytes, position))
}
