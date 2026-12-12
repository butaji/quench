//! `internalBinding('buffer')` (src/node_buffer.cc): the byte, string and search
//! primitives Node's lib/buffer.js and lib/internal/buffer.js build `Buffer` from.
use super::string_decoder_codec::ENCODINGS;
use crate::modules::buffer_codec as codec;
use crate::modules::buffer_shared_vm::view_bytes;
use crate::modules::js::{Context, THIRD_ARGUMENT, arg};
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

#[path = "buffer_binding_shared_vm/base64.rs"]
mod base64;
#[path = "buffer_binding_shared_vm/byte_ops.rs"]
mod byte_ops;
#[path = "buffer_binding_shared_vm/natives.rs"]
mod natives;
#[path = "buffer_binding_shared_vm/search.rs"]
mod search;
#[path = "buffer_binding_shared_vm/text.rs"]
mod text;

pub(crate) use base64::{atob, btoa, forgiving_base64};
pub(crate) use byte_ops::{
    array_buffer_aligned_offset, compare, create_unsafe_array_buffer, set_detach_key, swap16,
    swap32, swap64,
};
use byte_ops::{check_compare_starts, compare_bytes, copy_bytes, fill_pattern};
pub(crate) use natives::binding;
use search::{Needle, index_of, index_of_offset, search_width};
pub(crate) use text::writable_prefix;
pub(crate) use text::{
    ascii_slice, ascii_write, base64_slice, base64_write, base64url_slice, base64url_write,
    byte_length_utf8, decode_bytes, hex_slice, hex_write, latin1_slice, latin1_write,
    string_length_utf8, ucs2_slice, ucs2_write, utf8_slice, utf8_write,
};
use text::{decode_slice, encoded_string};

/// `kMaxLength`: v8::TypedArray::kMaxByteLength on 64-bit hosts, the largest integer
/// a double represents exactly.
const MAX_LENGTH: u64 = quench_runtime::units::MAX_SAFE_INTEGER_U64;
/// Bytes per UCS-2 code unit.
const UCS2_WIDTH: usize = std::mem::size_of::<u16>();
/// Node's `fill` results lib/buffer.js turns into errors.
pub(crate) const FILL_INVALID_VALUE: f64 = -1.0;
const FILL_OUT_OF_BOUNDS: f64 = -2.0;
/// Bits per byte, for unpacking the little-endian WebSocket mask word.
const MASK_BYTE_BITS: u32 = u8::BITS;
/// Bytes in a WebSocket mask (RFC 6455, section 5.3).
const MASK_BYTES: usize = std::mem::size_of::<u32>();

// Argument slots of `internalBinding('buffer')` calls (src/node_buffer.cc), by the parameter
// each one carries. Slot zero is the buffer or source; slots are shared where the parameter is.
/// `targetStart` of `compareOffset` and `copy`.
const TARGET_START_ARG: usize = 2;
/// `sourceStart` of `compareOffset`, `copy` and `copyArrayBuffer`.
const SOURCE_START_ARG: usize = 3;
/// `targetEnd` of `compareOffset`.
const COMPARE_TARGET_END_ARG: usize = 4;
/// `sourceEnd` of `compareOffset`.
const COMPARE_SOURCE_END_ARG: usize = 5;
/// `count` of `copy` and `copyArrayBuffer`.
const COUNT_ARG: usize = 4;
/// The source buffer of `copyArrayBuffer`.
const ARRAY_BUFFER_SOURCE_ARG: usize = 2;
/// A byte offset: `fill`'s start, `mask`, `write` and the `indexOf` family.
const OFFSET_ARG: usize = 2;
/// `end` of `fill`.
const FILL_END_ARG: usize = 3;
/// `encoding` of `fill`.
const FILL_ENCODING_ARG: usize = 4;
/// A byte length: `mask`'s length and `write`'s length.
const LENGTH_ARG: usize = 3;
/// The little-endian mask word of `mask`.
const MASK_WORD_ARG: usize = 4;
/// `end` of `slice`.
const SLICE_END_ARG: usize = THIRD_ARGUMENT;
/// `encoding` of `indexOfString` and `indexOfBuffer`.
const INDEX_OF_ENCODING_ARG: usize = 3;
/// `forward` of `indexOfString` and `indexOfBuffer`.
const INDEX_OF_FORWARD_ARG: usize = 4;
/// `end` of `indexOfString` and `indexOfBuffer`.
const INDEX_OF_END_ARG: usize = 5;
/// `forward` of `indexOfNumber`.
const INDEX_OF_NUMBER_FORWARD_ARG: usize = 3;
/// `end` of `indexOfNumber`.
const INDEX_OF_NUMBER_END_ARG: usize = 4;

/// `THROW_AND_RETURN_UNLESS_BUFFER`: the byte length of an ArrayBufferView.
fn view_length(c: &mut Context<'_>, value: RootId) -> Result<usize, RootedError> {
    if !c.has_builtin_brand_rooted(value, BuiltinBrand::ArrayBufferView)? {
        return Err(throw_plain_coded(
            c,
            Plain::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "argument must be a buffer",
        ));
    }
    Ok(byte_length(c, value))
}

/// The current byte length of an ArrayBuffer or view; zero once detached.
fn byte_length(c: &Context<'_>, value: RootId) -> usize {
    c.with_buffer_bytes_rooted(value, <[u8]>::len)
        .unwrap_or_default()
}

/// `THROW_AND_RETURN_IF_NOT_STRING(env, value, "argument")`.
fn string_units(c: &mut Context<'_>, value: RootId) -> Result<Vec<u16>, RootedError> {
    match c.string_code_units(value)? {
        Some(units) => Ok(units),
        None => Err(not_a_string(c)),
    }
}

/// The TypeError a binding that takes a string throws for any other argument.
fn not_a_string(c: &mut Context<'_>) -> RootedError {
    throw_plain_coded(
        c,
        Plain::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        "argument must be a string",
    )
}

/// The RangeError a binding throws for an index or bound outside its buffer.
fn out_of_range(c: &mut Context<'_>, message: &str) -> RootedError {
    throw_plain_coded(
        c,
        Plain::RangeError,
        crate::modules::codes::OUT_OF_RANGE,
        message,
    )
}

/// `ParseArrayIndex`: `default` for undefined, `None` for a negative integer.
fn parse_array_index(
    c: &mut Context<'_>,
    value: RootId,
    default: usize,
) -> Result<Option<usize>, RootedError> {
    if c.rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(Some(default));
    }
    let integer = integer(c, value)?;
    Ok((integer >= 0.0).then(|| integer.min(usize::MAX as f64) as usize))
}

fn index(c: &mut Context<'_>, value: RootId, default: usize) -> Result<usize, RootedError> {
    parse_array_index(c, value, default)?.ok_or_else(|| out_of_range(c, "Index out of range"))
}

/// `ParseArrayIndex` of the argument at `position`, defaulting to `default`.
fn index_arg(
    c: &mut Context<'_>,
    args: &[RootId],
    position: usize,
    default: usize,
) -> Result<usize, RootedError> {
    let value = arg(c, args, position);
    index(c, value, default)
}

/// `Value::IntegerValue`: ToNumber truncated toward zero, NaN as zero.
fn integer(c: &mut Context<'_>, value: RootId) -> Result<f64, RootedError> {
    let number = c.to_number(value)?;
    Ok(if number.is_nan() { 0.0 } else { number.trunc() })
}

/// An argument lib/buffer.js has already validated as a non-negative size.
fn size(c: &mut Context<'_>, args: &[RootId], position: usize) -> Result<usize, RootedError> {
    let value = arg(c, args, position);
    Ok(integer(c, value)?.clamp(0.0, usize::MAX as f64) as usize)
}

/// `args[i].As<Integer>()->Value()` for a validated numeric argument.
fn signed(c: &mut Context<'_>, args: &[RootId], position: usize) -> Result<i64, RootedError> {
    let value = arg(c, args, position);
    Ok(integer(c, value)? as i64)
}

/// The encoding behind the `encodingsMap` id lib/buffer.js passes.
fn encoding_id(
    c: &mut Context<'_>,
    args: &[RootId],
    position: usize,
) -> Result<&'static str, RootedError> {
    let id = size(c, args, position)?;
    Ok(match ENCODINGS.get(id) {
        Some(&"buffer") | None => "utf8",
        Some(name) => name,
    })
}

/// `compareOffset(source, target, targetStart, sourceStart, targetEnd, sourceEnd)`.
pub(crate) fn compare_offset(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let target = arg(c, args, 1);
    let source_length = view_length(c, source)?;
    let target_length = view_length(c, target)?;
    let target_start = index_arg(c, args, TARGET_START_ARG, 0)?;
    let source_start = index_arg(c, args, SOURCE_START_ARG, 0)?;
    let target_end = index_arg(c, args, COMPARE_TARGET_END_ARG, target_length)?;
    let source_end = index_arg(c, args, COMPARE_SOURCE_END_ARG, source_length)?;
    check_compare_starts(c, source_start, source_length, target_start, target_length)?;
    let source_span = source_end.saturating_sub(source_start);
    let target_span = target_end.saturating_sub(target_start);
    let count = source_span
        .min(target_span)
        .min(source_length - source_start);
    let order = c.with_buffer_bytes_rooted(source, |source| {
        c.with_view_bytes_rooted(target, |target_bytes| {
            let compared = target_bytes
                .get(target_start..target_start + count)
                .unwrap_or_default();
            let source = source
                .get(source_start..source_start + compared.len())
                .unwrap_or_default();
            compare_bytes(source, compared, source_span, target_span)
        })
    });
    Ok(c.number(order.flatten().unwrap_or_default()))
}

/// `copy(source, target, targetStart, sourceStart, count)`: the bytes copied, none into a
/// detached or immutable target.
pub(crate) fn copy(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let target = arg(c, args, 1);
    let target_start = size(c, args, TARGET_START_ARG)?;
    let source_start = size(c, args, SOURCE_START_ARG)?;
    let count = size(c, args, COUNT_ARG)?;
    let copied = copy_bytes(c, source, source_start, target, target_start, count);
    Ok(c.number(copied as f64))
}

/// `fill(buffer, value, start, end, encoding)`: undefined, or Node's -1/-2 failure results.
pub(crate) fn fill(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let length = view_length(c, view)?;
    let start = index_arg(c, args, OFFSET_ARG, 0)?;
    let end = index_arg(c, args, FILL_END_ARG, 0)?;
    if start > end || end > length {
        return Ok(c.number(FILL_OUT_OF_BOUNDS));
    }
    let count = end - start;
    let value = arg(c, args, 1);
    let encoding = arg(c, args, FILL_ENCODING_ARG);
    let pattern = fill_pattern(c, value, encoding, count)?;
    if pattern.is_empty() && count > 0 {
        return Ok(c.number(FILL_INVALID_VALUE));
    }
    c.with_buffer_bytes_mut_rooted(view, |bytes| {
        for (byte, value) in bytes[start..end].iter_mut().zip(pattern.iter().cycle()) {
            *byte = *value;
        }
    });
    Ok(c.undefined())
}

/// `copyArrayBuffer(target, targetOffset, source, sourceOffset, count)`.
pub(crate) fn copy_array_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = arg(c, args, 0);
    let target_start = size(c, args, 1)?;
    let source = arg(c, args, ARRAY_BUFFER_SOURCE_ARG);
    let source_start = size(c, args, SOURCE_START_ARG)?;
    let count = size(c, args, COUNT_ARG)?;
    if copy_bytes(c, source, source_start, target, target_start, count) != count {
        return Err(RootedError::host(
            "copyArrayBuffer range exceeds its buffers",
        ));
    }
    Ok(c.undefined())
}

/// `mask(source, destination, offset, length, mask)`: XOR `length` source bytes into the
/// destination at `offset` with the little-endian mask word; false for an immutable
/// destination.
pub(crate) fn mask(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let destination = arg(c, args, 1);
    let offset = size(c, args, OFFSET_ARG)?;
    let length = size(c, args, LENGTH_ARG)?;
    let word = arg(c, args, MASK_WORD_ARG);
    let word = c.to_number(word)? as u32;
    let pattern: [u8; MASK_BYTES] =
        std::array::from_fn(|index| (word >> (MASK_BYTE_BITS * index as u32)) as u8);
    let mut bytes = view_bytes(c, source);
    bytes.truncate(length);
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte ^= pattern[index % MASK_BYTES];
    }
    let written = c.with_buffer_bytes_mut_rooted(destination, |destination| {
        destination[offset..offset + bytes.len()].copy_from_slice(&bytes);
    });
    Ok(c.boolean(written.is_some()))
}

/// `StringSlice<encoding>(buffer, start, end)`.
fn slice(c: &mut Context<'_>, args: &[RootId], encoding: &str) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let length = view_length(c, view)?;
    if length == 0 {
        return Ok(c.string_rooted(""));
    }
    let start = index_arg(c, args, 1, 0)?;
    let end = index_arg(c, args, SLICE_END_ARG, length)?;
    if end <= start {
        return Ok(c.string_rooted(""));
    }
    if end > length {
        return Err(out_of_range(c, "Index out of range"));
    }
    decode_slice(c, view, start, end, encoding)
}

/// `StringWrite<encoding>(buffer, string, offset, length)`, also the static one-byte writes.
fn write(c: &mut Context<'_>, args: &[RootId], encoding: &str) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let length = view_length(c, view)?;
    let string = arg(c, args, 1);
    let encoded = encoded_string(c, string, encoding)?;
    let offset = index_arg(c, args, OFFSET_ARG, 0)?;
    if offset > length {
        return Err(throw_plain_coded(
            c,
            Plain::RangeError,
            crate::modules::codes::BUFFER_OUT_OF_BOUNDS,
            "\"offset\" is outside of buffer bounds",
        ));
    }
    let remaining = length - offset;
    let capacity = index_arg(c, args, LENGTH_ARG, remaining)?.min(remaining);
    if capacity == 0 {
        return Ok(c.number(0.0));
    }
    let count = writable_prefix(&encoded, encoding, capacity);
    let written = c.with_buffer_bytes_mut_rooted(view, |bytes| {
        bytes[offset..offset + count].copy_from_slice(&encoded[..count]);
        count
    });
    Ok(c.number(written.unwrap_or_default() as f64))
}

/// `indexOfString(buffer, needle, offset, encoding, forward, end)`.
pub(crate) fn index_of_string(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let needle = arg(c, args, 1);
    let needle = string_units(c, needle)?;
    let offset = signed(c, args, OFFSET_ARG)?;
    let encoding = encoding_id(c, args, INDEX_OF_ENCODING_ARG)?;
    let forward = arg(c, args, INDEX_OF_FORWARD_ARG);
    let forward = c.truthy_rooted(forward)?;
    let end = signed(c, args, INDEX_OF_END_ARG)?;
    view_length(c, view)?;
    let needle = codec::encode_units(&needle, encoding);
    let width = search_width(encoding);
    let found = c.with_buffer_bytes_rooted(view, |haystack| {
        index_of(
            haystack,
            &needle,
            offset,
            end,
            forward,
            width,
            Needle::String,
        )
    });
    Ok(c.number(found.unwrap_or(-1.0)))
}

/// `indexOfBuffer(buffer, needle, offset, encoding, forward, end)`.
pub(crate) fn index_of_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let needle = arg(c, args, 1);
    let offset = signed(c, args, OFFSET_ARG)?;
    let encoding = encoding_id(c, args, INDEX_OF_ENCODING_ARG)?;
    let forward = arg(c, args, INDEX_OF_FORWARD_ARG);
    let forward = c.truthy_rooted(forward)?;
    let end = signed(c, args, INDEX_OF_END_ARG)?;
    view_length(c, view)?;
    view_length(c, needle)?;
    let needle = view_bytes(c, needle);
    let width = search_width(encoding);
    let found = c.with_buffer_bytes_rooted(view, |haystack| {
        index_of(
            haystack,
            &needle,
            offset,
            end,
            forward,
            width,
            Needle::Buffer,
        )
    });
    Ok(c.number(found.unwrap_or(-1.0)))
}

/// `indexOfNumber(buffer, byte, offset, forward, end)`.
pub(crate) fn index_of_number(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let needle = size(c, args, 1)? as u8;
    let offset = signed(c, args, OFFSET_ARG)?;
    let forward = arg(c, args, INDEX_OF_NUMBER_FORWARD_ARG);
    let forward = c.truthy_rooted(forward)?;
    let end = signed(c, args, INDEX_OF_NUMBER_END_ARG)?;
    view_length(c, view)?;
    let found = c.with_buffer_bytes_rooted(view, |bytes| {
        let start =
            index_of_offset(bytes.len(), offset, 1, forward).filter(|_| !bytes.is_empty())?;
        let search_end = (end.max(0) as usize).min(bytes.len());
        if forward {
            let from = bytes.get(start..search_end)?;
            memchr::memchr(needle, from).map(|position| position + start)
        } else {
            memchr::memrchr(needle, &bytes[..(start + 1).min(search_end)])
        }
    });
    Ok(c.number(found.flatten().map_or(-1.0, |position| position as f64)))
}
