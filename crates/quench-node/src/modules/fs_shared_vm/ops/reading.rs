//! The `read` operation: which arguments a read names in each layout, and the transfer.

use super::transfer::read_into;
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// `validateOffsetLengthRead(offset, length, bufferLength)`.
fn offset_length_read(
    c: &mut Context<'_>,
    offset: f64,
    length: f64,
    capacity: usize,
    length_root: RootId,
    offset_root: RootId,
) -> Result<(), RootedError> {
    if offset < 0.0 {
        return Err(out_of_range(
            c,
            "offset",
            ">= 0",
            offset_root,
            Decoration::Shown,
        ));
    }
    if length < 0.0 {
        return Err(out_of_range(
            c,
            "length",
            ">= 0",
            length_root,
            Decoration::Shown,
        ));
    }
    if offset + length > capacity as f64 {
        return Err(out_of_range(
            c,
            "length",
            &format!("<= {}", capacity as f64 - offset),
            length_root,
            Decoration::Shown,
        ));
    }
    Ok(())
}

/// The arguments of a read: `(buffer, offset, length, position)` in any of Node's layouts.
struct ReadRequest {
    buffer: RootId,
    offset: RootId,
    length: RootId,
    position: RootId,
}

/// `readSync(fd, buffer, offset, length, position)`, `readSync(fd, buffer, options)`, and the
/// callback (`read(fd, [buffer | options], ...)`) and `filehandle.read` layouts: the buffer, the
/// options object (`undefined` when there is none) and the positional arguments.
fn read_layout(
    c: &mut Context<'_>,
    args: &[RootId],
    given: usize,
    flavor: Flavor,
) -> Result<(ReadRequest, RootId), RootedError> {
    let undefined = c.undefined();
    let mut request = ReadRequest {
        buffer: args[1],
        offset: args[THIRD],
        length: args[FOURTH],
        position: args[FIFTH],
    };
    let mut options = undefined;
    if flavor != Flavor::Sync && !args::is_view(c, request.buffer)? {
        (request.buffer, options) = options_first(c, request.buffer)?;
        (request.offset, request.length, request.position) = (undefined, undefined, undefined);
    } else if given <= THIRD + 1
        || c.is_object_rooted(request.offset)?
        || c.rooted_value(request.offset)
            .is_some_and(|value| value.is_null())
    {
        options = offset_options(c, request.offset)?;
        (request.offset, request.length, request.position) = (undefined, undefined, undefined);
    }
    Ok((request, options))
}

/// `read(fd, options)` and `filehandle.read(options)`: the buffer the options name, allocated
/// when they name none, and the options object.
fn options_first(c: &mut Context<'_>, first: RootId) -> Result<(RootId, RootId), RootedError> {
    args::nullable_object(c, first, "options")?;
    let options = first;
    let buffer = if is_nullish(c, options) {
        c.undefined()
    } else {
        get(c, options, "buffer")?
    };
    let buffer = if is_undefined(c, buffer) {
        crate::modules::buffer_shared_vm::from_vec(c, vec![0; DEFAULT_READ_BUFFER])?
    } else {
        buffer
    };
    Ok((buffer, options))
}

/// The options object of `readSync(fd, buffer, options)`: the third argument, which must be an
/// object or nullish when given.
fn offset_options(c: &mut Context<'_>, offset: RootId) -> Result<RootId, RootedError> {
    if !is_undefined(c, offset) {
        args::nullable_object(c, offset, "options")?;
    }
    Ok(offset)
}

/// The arguments of a read, in the layout the call uses and with the options' fields read.
fn read_request(
    c: &mut Context<'_>,
    args: &[RootId],
    given: usize,
    flavor: Flavor,
) -> Result<ReadRequest, RootedError> {
    let (mut request, options) = read_layout(c, args, given, flavor)?;
    ensure_built(args::is_view(c, request.buffer)?, || {
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            request.buffer,
            "buffer",
            "an instance of Buffer, TypedArray, or DataView",
        )
    })?;
    if !is_nullish(c, options) {
        request.offset = get(c, options, "offset")?;
        request.length = get(c, options, "length")?;
        request.position = get(c, options, "position")?;
    }
    Ok(request)
}

/// The offset and length a read transfers: a missing offset is zero, and a missing length is the
/// rest of the buffer.
fn read_window(
    c: &mut Context<'_>,
    request: &ReadRequest,
    capacity: usize,
) -> Result<(f64, f64), RootedError> {
    let offset = if is_undefined(c, request.offset) {
        0.0
    } else {
        args::integer(c, request.offset, "offset", 0.0, args::MAX_SAFE_INTEGER)?
    };
    let length = if is_undefined(c, request.length) {
        capacity as f64 - offset
    } else {
        let zero = c.number(0.0);
        let truncated = c.bitwise_or_rooted(request.length, zero)?;
        c.to_number(truncated)?
    };
    Ok((offset, length))
}

/// `readSync`, the callback and promise reads: the bytes read into the buffer, or the error the
/// read failed with.
pub(super) fn read(c: &mut Context<'_>, args: &[RootId], given: usize, flavor: Flavor) -> Call {
    let fd = args::fd(c, args[0])?;
    let request = read_request(c, args, given, flavor)?;
    let capacity = args::byte_length(c, request.buffer)?;
    let (offset, length) = read_window(c, &request, capacity)?;
    let length_root = c.number(length);
    let transfer = |count: usize| Reply::Transfer {
        count,
        data: request.buffer,
        kind: Transfer::Read,
    };
    if length == 0.0 {
        return Ok(Ok(transfer(0)));
    }
    if capacity == 0 {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            request.buffer,
            "buffer",
            "is empty and cannot be written",
        )?);
    }
    let offset_root = c.number(offset);
    offset_length_read(c, offset, length, capacity, length_root, offset_root)?;
    let position = super::transfer::position(c, request.position, length)?;
    let read = read_into(
        c,
        fd,
        request.buffer,
        offset as usize,
        length as usize,
        position,
    );
    Ok(failure::check(c, read, Syscall::bare("read")).map(transfer))
}
