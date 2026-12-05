//! Buffer helpers of the zlib module: allocation, slicing, joining, the output size limit and the flush chunks.

use crate::modules::js::{Context, Outcome, call_method};
use quench_runtime::{RootId, RootedError};

use super::families::FLUSH_ORDER;
use super::validation::{range_error, thrown};
use super::{Internal, internal};

// ---------------------------------------------------------------------------------------
// Buffers
// ---------------------------------------------------------------------------------------

pub(super) fn buffer_class(c: &mut Context<'_>) -> Outcome {
    crate::modules::buffer_shared_vm::fast_buffer(c)
}

/// `Buffer.allocUnsafe(size)`.
pub(super) fn allocate(c: &mut Context<'_>, size: f64) -> Outcome {
    crate::modules::buffer_shared_vm::from_vec(c, vec![0; size as usize])
}

/// `new FastBuffer()`: an empty Buffer.
pub(super) fn empty_buffer(c: &mut Context<'_>) -> Outcome {
    crate::modules::buffer_shared_vm::from_bytes(c, &[])
}

/// `Buffer.from(arrayBuffer, offset, length)`: a Buffer over the same memory.
pub(super) fn buffer_over(c: &mut Context<'_>, memory: &[RootId]) -> Outcome {
    let class = crate::modules::buffer_shared_vm::fast_buffer_constructor(c)?;
    c.construct_rooted(class, class, memory)
}

pub(super) fn flush_buffers(c: &mut Context<'_>) -> Outcome {
    let flag = internal(c, Internal::FlushFlag)?;
    let buffers = c.array_rooted(&[])?;
    for flush in FLUSH_ORDER {
        let buffer = empty_buffer(c)?;
        let value = c.number(flush);
        c.set_property_rooted(buffer, flag, value, buffer)?;
        let index = c.number(flush);
        c.set_property_rooted(buffers, index, buffer, buffers)?;
    }
    Ok(buffers)
}

pub(super) fn slice(c: &mut Context<'_>, buffer: RootId, offset: f64, length: f64) -> Outcome {
    let bounds = [offset, offset + length].map(|value| c.number(value));
    call_method(c, buffer, "slice", &bounds)
}

/// The output as one Buffer: empty, the only piece, or the pieces joined.
pub(super) fn concat(c: &mut Context<'_>, buffers: &[RootId], length: f64) -> Outcome {
    match buffers {
        [] => empty_buffer(c),
        [only] => Ok(*only),
        _ => {
            let list = c.array_rooted(buffers)?;
            let length = c.number(length);
            let class = buffer_class(c)?;
            call_method(c, class, "concat", &[list, length])
        }
    }
}

/// `ERR_BUFFER_TOO_LARGE(maximum)`.
pub(super) fn buffer_too_large(c: &mut Context<'_>, maximum: f64) -> RootedError {
    let built = create_buffer_too_large(c, maximum);
    thrown(c, built)
}

pub(super) fn create_buffer_too_large(c: &mut Context<'_>, maximum: f64) -> Outcome {
    let maximum = c.number(maximum);
    let maximum = c.to_string(maximum)?;
    range_error(
        c,
        &format!("Cannot create a Buffer larger than {maximum} bytes"),
        crate::modules::codes::BUFFER_TOO_LARGE,
    )
}
