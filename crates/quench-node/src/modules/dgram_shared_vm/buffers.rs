//! The Buffer views of a datagram payload: slices and lists of bytes.

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::ensure_built;

pub(super) const BUFFER_TYPES: &str =
    "of type string or an instance of Buffer, TypedArray, or DataView";

fn is_view(c: &Context<'_>, value: RootId) -> bool {
    c.with_view_bytes_rooted(value, |_| ()).is_some()
}

pub(super) fn buffer_class(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    // A lazy global read by name: its getter is linked with this read.
    let _ = operation!("bufferGlobalGet");
    get(c, global, "Buffer")
}

/// A Buffer over the bytes of `view`.
fn view_buffer(c: &mut Context<'_>, view: RootId) -> Outcome {
    let buffer = buffer_class(c)?;
    let store = get(c, view, "buffer")?;
    let offset = get(c, view, "byteOffset")?;
    let length = get(c, view, "byteLength")?;
    call_method(c, buffer, "from", &[store, offset, length])
}

/// Throws ERR_BUFFER_OUT_OF_BOUNDS when the slice's start or end passes `size`.
fn check_slice_bounds(
    c: &mut Context<'_>,
    offset: f64,
    length: f64,
    size: f64,
) -> Result<(), RootedError> {
    for (name, end) in [("offset", offset), ("length", offset + length)] {
        if end > size {
            let error = c.range_error_rooted(&format!("\"{name}\" is outside of buffer bounds"))?;
            crate::modules::node_errors_shared_vm::decorate_range_error(
                c,
                error,
                crate::modules::codes::BUFFER_OUT_OF_BOUNDS,
            )?;
            return Err(c.throw(error));
        }
    }
    Ok(())
}

/// `sliceBuffer(buffer, offset, length)`.
pub(super) fn slice_buffer(
    c: &mut Context<'_>,
    buffer: RootId,
    offset: RootId,
    length: RootId,
) -> Outcome {
    let buffer = if c.string_text(buffer)?.is_some() {
        let class = buffer_class(c)?;
        call_method(c, class, "from", &[buffer])?
    } else if is_view(c, buffer) {
        buffer
    } else {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                buffer,
                "buffer",
                BUFFER_TYPES,
            )?,
        );
    };
    let offset = f64::from(quench_runtime::units::to_uint32(c.to_number(offset)?));
    let length = f64::from(quench_runtime::units::to_uint32(c.to_number(length)?));
    let size = get(c, buffer, "byteLength")?;
    let size = number_option(c, size).unwrap_or(0.0);
    check_slice_bounds(c, offset, length, size)?;
    let class = buffer_class(c)?;
    let store = get(c, buffer, "buffer")?;
    let base = get(c, buffer, "byteOffset")?;
    let base = number_option(c, base).unwrap_or(0.0);
    let start = c.number(base + offset);
    let length = c.number(length);
    call_method(c, class, "from", &[store, start, length])
}

/// `buffer` as a list of Buffers, or None when an entry is not bytes.
pub(super) fn buffer_list(
    c: &mut Context<'_>,
    buffer: RootId,
) -> Result<Option<Vec<RootId>>, RootedError> {
    if !c.is_array_rooted(buffer)? {
        if c.string_text(buffer)?.is_some() {
            let class = buffer_class(c)?;
            return Ok(Some(vec![call_method(c, class, "from", &[buffer])?]));
        }
        ensure_built(is_view(c, buffer), || {
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                buffer,
                "buffer",
                BUFFER_TYPES,
            )
        })?;
        return Ok(Some(vec![buffer]));
    }
    let mut list = Vec::new();
    for entry in c.array_like_values_rooted(buffer)? {
        if c.string_text(entry)?.is_some() {
            let class = buffer_class(c)?;
            list.push(call_method(c, class, "from", &[entry])?);
        } else if is_view(c, entry) {
            list.push(view_buffer(c, entry)?);
        } else {
            return Ok(None);
        }
    }
    Ok(Some(list))
}
