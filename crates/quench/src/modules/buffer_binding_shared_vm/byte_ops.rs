//! The byte helpers and natives of `internalBinding('buffer')`: copies, comparisons, fill
//! patterns, byte swaps and the ArrayBuffer helpers.
use crate::modules::util_shared_vm::out_of_range;
use super::text::writable_prefix;
use super::*;
use crate::modules::buffer_codec as codec;
use crate::modules::buffer_shared_vm::view_bytes;

/// Copy between two buffers or views, clamped to both ranges. The source is read first,
/// so one buffer's lock is never held while the other is taken.
pub(super) fn copy_bytes(
    c: &mut Context<'_>,
    source: RootId,
    source_start: usize,
    target: RootId,
    target_start: usize,
    count: usize,
) -> usize {
    let bytes = c.with_buffer_bytes_rooted(source, |bytes| {
        let start = source_start.min(bytes.len());
        bytes[start..start + count.min(bytes.len() - start)].to_vec()
    });
    let Some(bytes) = bytes else {
        return 0;
    };
    let written = c.with_buffer_bytes_mut_rooted(target, |target| {
        let start = target_start.min(target.len());
        let count = bytes.len().min(target.len() - start);
        target[start..start + count].copy_from_slice(&bytes[..count]);
        count
    });
    written.unwrap_or_default()
}

/// `normalizeCompareVal`: memcmp's sign, or the length order when the prefix is equal.
pub(super) fn compare_bytes(
    source: &[u8],
    target: &[u8],
    source_length: usize,
    target_length: usize,
) -> f64 {
    let ordering = source.cmp(target).then(source_length.cmp(&target_length));
    f64::from(ordering as i8)
}

pub(crate) fn compare(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let target = arg(c, args, 1);
    view_length(c, source)?;
    view_length(c, target)?;
    let target = view_bytes(c, target);
    let order = c.with_buffer_bytes_rooted(source, |source| {
        let shared = source.len().min(target.len());
        compare_bytes(
            &source[..shared],
            &target[..shared],
            source.len(),
            target.len(),
        )
    });
    Ok(c.number(order.unwrap_or_default()))
}

/// The start checks of `compareOffset`: `sourceStart` first, then `targetStart`.
pub(super) fn check_compare_starts(
    c: &mut Context<'_>,
    source_start: usize,
    source_length: usize,
    target_start: usize,
    target_length: usize,
) -> Result<(), RootedError> {
    if source_start > source_length {
        return Err(out_of_range(
            c,
            "The value of \"sourceStart\" is out of range.",
        ));
    }
    if target_start > target_length {
        return Err(out_of_range(
            c,
            "The value of \"targetStart\" is out of range.",
        ));
    }
    Ok(())
}

/// The bytes `fill` repeats: a view's bytes, an encoded string, or the low byte of a number.
pub(super) fn fill_pattern(
    c: &mut Context<'_>,
    value: RootId,
    encoding: RootId,
    count: usize,
) -> Result<Vec<u8>, RootedError> {
    if c.has_builtin_brand_rooted(value, BuiltinBrand::ArrayBufferView)? {
        return Ok(view_bytes(c, value));
    }
    match c.string_code_units(value)? {
        Some(units) => fill_string_pattern(c, encoding, &units, count),
        None => Ok(vec![fill_byte(c, value)?]),
    }
}

/// A string `fill` writes in `encoding` (the argument's text), cut to whole characters for
/// the encodings other than UTF-8 and UCS-2.
fn fill_string_pattern(
    c: &mut Context<'_>,
    encoding: RootId,
    units: &[u16],
    count: usize,
) -> Result<Vec<u8>, RootedError> {
    let encoding = c.string_text(encoding)?;
    let encoding = encoding
        .as_deref()
        .and_then(codec::canonical_encoding)
        .unwrap_or("utf8");
    let mut encoded = codec::encode_units(units, encoding);
    // Encodings other than UTF-8 and UCS-2 write whole characters into the range.
    if !matches!(encoding, "utf8" | "utf16le") {
        encoded.truncate(writable_prefix(&encoded, encoding, count));
    }
    Ok(encoded)
}

/// `Uint32Value(value) & 255`: the low byte of ToUint32.
fn fill_byte(c: &mut Context<'_>, value: RootId) -> Result<u8, RootedError> {
    let number = c.to_number(value)?;
    Ok(if number.is_finite() {
        number.trunc().rem_euclid(f64::from(u32::MAX) + 1.0) as u32 as u8
    } else {
        0
    })
}

/// `createUnsafeArrayBuffer(size)`; the VM's buffers are always zero-filled.
pub(crate) fn create_unsafe_array_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if args.len() != 1 {
        let error = c.range_error_rooted("Invalid array buffer length")?;
        return Err(c.throw(error));
    }
    let constructor = c.host_function_data()?;
    c.construct_rooted(constructor, constructor, args)
}

/// `arrayBufferAlignedOffset(arrayBuffer, alignment)`; the alignment is validated in JS.
pub(crate) fn array_buffer_aligned_offset(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let buffer = arg(c, args, 0);
    let alignment = size(c, args, 1)?;
    let offset = c.array_buffer_aligned_offset_rooted(buffer, alignment)?;
    Ok(c.number(offset as f64))
}

/// `setDetachKey(arrayBuffer, key)`: only a matching key may detach the buffer, which the VM
/// represents as its forbidden-transfer mark.
pub(crate) fn set_detach_key(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let buffer = arg(c, args, 0);
    c.mark_untransferable_rooted(buffer)?;
    Ok(c.undefined())
}

fn swap(c: &mut Context<'_>, args: &[RootId], width: usize) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    c.with_buffer_bytes_mut_rooted(view, |bytes| {
        bytes.chunks_exact_mut(width).for_each(<[u8]>::reverse)
    });
    Ok(c.undefined())
}

macro_rules! swaps {
    ($($name:ident => $width:ty;)*) => {$(
        pub(crate) fn $name(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
            swap(c, args, std::mem::size_of::<$width>())
        }
    )*};
}

swaps! {
    swap16 => u16;
    swap32 => u32;
    swap64 => u64;
}
