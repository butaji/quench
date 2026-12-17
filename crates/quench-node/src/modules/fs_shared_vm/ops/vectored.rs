//! The vectored operations `readv` and `writev`: one transfer per buffer, in order.

use super::transfer::{number_or, read_into, write_bytes};
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;

/// `readv(fd, buffers, position)` and `writev(fd, buffers, position)`.
pub(super) fn vector(c: &mut Context<'_>, args: &[RootId], kind: Transfer) -> Call {
    let fd = args::fd(c, args[0])?;
    let buffers = args[1];
    let views = vector_views(c, buffers)?;
    let position = args[THIRD];
    let position = if number_or(c, position).is_some() {
        super::transfer::position(c, position, 0.0)?
    } else {
        None
    };
    let total = move_views(c, fd, views, kind, position)?;
    Ok(total.map(|count| Reply::Transfer {
        count,
        data: buffers,
        kind,
    }))
}

/// The views of a vectored call, which must all be views in an array.
fn vector_views(c: &mut Context<'_>, buffers: RootId) -> Result<Vec<RootId>, RootedError> {
    let views = if c.is_array_rooted(buffers)? {
        c.array_like_values_rooted(buffers)?
    } else {
        Vec::new()
    };
    let mut valid = c.is_array_rooted(buffers)?;
    for view in &views {
        valid &= args::is_view(c, *view)?;
    }
    ensure_built(valid, || {
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            buffers,
            "buffers",
            "an ArrayBufferView[]",
        )
    })?;
    Ok(views)
}

/// Transfers each view in turn from `position`, stopping at the first short transfer: the bytes
/// moved in total, or the host error the transfer failed with.
fn move_views(
    c: &mut Context<'_>,
    fd: i32,
    views: Vec<RootId>,
    kind: Transfer,
    mut position: Option<u64>,
) -> Result<Result<usize, RootedError>, RootedError> {
    let mut total = 0;
    for view in views {
        let length = args::byte_length(c, view)?;
        let moved = move_view(c, fd, view, length, kind, position);
        let syscall = if kind == Transfer::Readv {
            "read"
        } else {
            "write"
        };
        let moved = match failure::check(c, moved, Syscall::bare(syscall)) {
            Ok(moved) => moved,
            Err(error) => return Ok(Err(error)),
        };
        total += moved;
        position = position.map(|position| position + moved as u64);
        if moved < length {
            break;
        }
    }
    Ok(Ok(total))
}

/// One view's transfer: a read into it, or a write of its bytes.
fn move_view(
    c: &mut Context<'_>,
    fd: i32,
    view: RootId,
    length: usize,
    kind: Transfer,
    position: Option<u64>,
) -> io::Result<usize> {
    if kind == Transfer::Readv {
        read_into(c, fd, view, 0, length, position)
    } else {
        let bytes = c.view_bytes_rooted(view).unwrap_or_default();
        write_bytes(c, fd, &bytes, position)
    }
}
