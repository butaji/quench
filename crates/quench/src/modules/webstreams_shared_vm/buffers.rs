//! Buffers and ArrayBuffer views, read and copied without observable property access.

use super::*;

/// The buffer, byte offset and byte length of an ArrayBuffer view, read without
/// observable property access.
pub(crate) struct ViewParts {
    pub(crate) buffer: RootId,
    pub(crate) offset: usize,
    pub(crate) length: usize,
    /// Whether the view is a DataView rather than a typed array.
    pub(crate) data_view: bool,
}

pub(crate) fn view_parts(
    c: &mut Context<'_>,
    view: RootId,
) -> Result<Option<ViewParts>, RootedError> {
    if !c.has_builtin_brand_rooted(view, quench_runtime::BuiltinBrand::ArrayBufferView)? {
        return Ok(None);
    }
    let data_view = c.has_builtin_brand_rooted(view, quench_runtime::BuiltinBrand::DataView)?;
    let Some(storage) = c.buffer_storage_rooted(view)? else {
        let buffer = get(c, view, "buffer")?;
        return Ok(Some(ViewParts {
            buffer,
            offset: 0,
            length: 0,
            data_view,
        }));
    };
    Ok(Some(ViewParts {
        buffer: storage.buffer,
        offset: storage.byte_offset,
        length: storage.byte_length,
        data_view,
    }))
}

pub(crate) fn buffer_length(c: &mut Context<'_>, buffer: RootId) -> usize {
    c.with_buffer_bytes_rooted(buffer, <[u8]>::len).unwrap_or(0)
}

pub(crate) fn is_detached(c: &mut Context<'_>, buffer: RootId) -> Result<bool, RootedError> {
    let detached = get(c, buffer, "detached")?;
    c.truthy_rooted(detached)
}

/// `ArrayBufferPrototypeTransfer(buffer)`.
pub(crate) fn transfer(c: &mut Context<'_>, buffer: RootId) -> Outcome {
    let transfer = intrinsic(c, key::TRANSFER)?;
    c.call_rooted(transfer, buffer, &[])
}

/// `ArrayBufferPrototypeSlice(buffer, start, end)`.
pub(crate) fn slice(c: &mut Context<'_>, buffer: RootId, start: usize, end: usize) -> Outcome {
    let function = intrinsic(c, key::SLICE)?;
    let start = c.number(start as f64);
    let end = c.number(end as f64);
    c.call_rooted(function, buffer, &[start, end])
}

/// `new constructor(buffer, offset, length)`.
pub(crate) fn construct_view(
    c: &mut Context<'_>,
    constructor: RootId,
    buffer: RootId,
    offset: usize,
    length: usize,
) -> Outcome {
    let offset = c.number(offset as f64);
    let length = c.number(length as f64);
    c.construct_rooted(constructor, constructor, &[buffer, offset, length])
}

pub(crate) fn uint8_view(
    c: &mut Context<'_>,
    buffer: RootId,
    offset: usize,
    length: usize,
) -> Outcome {
    let constructor = intrinsic(c, key::UINT8_ARRAY)?;
    construct_view(c, constructor, buffer, offset, length)
}

/// Copies `count` bytes between two distinct buffers.
pub(crate) fn copy_bytes(
    c: &mut Context<'_>,
    to: RootId,
    to_index: usize,
    from: RootId,
    from_index: usize,
    count: usize,
) -> Done {
    let bytes = c
        .with_buffer_bytes_rooted(from, |bytes| bytes[from_index..from_index + count].to_vec())
        .unwrap_or_default();
    c.with_buffer_bytes_mut_rooted(to, |target| {
        target[to_index..to_index + bytes.len()].copy_from_slice(&bytes)
    });
    Ok(())
}
