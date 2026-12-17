//! Byte ranges of a Buffer: `compare` and `copy` over ranges, `slice`, `indexOf` and the
//! search operands the binding runs, `swap16`-style byte swaps, and `Buffer.copyBytesFrom`.
use super::*;
use crate::modules::js::number_option;
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::string_decoder_codec::ENCODINGS;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// The unit width `buf.swap16`-style methods assume when their data is missing.
const SWAP_UNIT_WIDTH: f64 = 2.0;

/// `compareOffset` over the four bounds `compare` read, as `[targetStart, sourceStart,
/// targetEnd, sourceEnd]`.
pub(super) fn compare_ranges(
    c: &mut Context<'_>,
    this: RootId,
    target: RootId,
    bounds: [usize; 4],
) -> Result<RootId, RootedError> {
    let [target_start, source_start, target_end, source_end] = bounds;
    if source_start >= source_end {
        return Ok(c.number(if target_start >= target_end {
            0.0
        } else {
            -1.0
        }));
    }
    if target_start >= target_end {
        return Ok(c.number(1.0));
    }
    let missing = c.undefined();
    let [t, s, te, se] = bounds.map(|value| c.number(value as f64));
    binding::compare_offset(c, missing, &[this, target, t, s, te, se])
}

/// `copy(target, targetStart, sourceStart, sourceEnd)` of `this`: the bytes copied.
pub(super) fn copy_into(
    c: &mut Context<'_>,
    this: RootId,
    target: RootId,
    args: [RootId; 3],
) -> Result<RootId, RootedError> {
    let [target_start, source_start, source_end] = args;
    let (source_length, target_length) = copy_views(c, this, target)?;
    let target_start = copy_target_start(c, target_start)?;
    let source_start = copy_source_start(c, source_start, source_length)?;
    let mut source_end = copy_source_end(c, source_end, source_length)?;
    if target_start >= target_length as f64 || source_start >= source_end {
        return Ok(c.number(0.0));
    }
    let room = target_length as f64 - target_start;
    if source_end - source_start > room {
        source_end = source_start + room;
    }
    let count = (source_end - source_start).min(source_length as f64 - source_start);
    if count <= 0.0 {
        return Ok(c.number(0.0));
    }
    let missing = c.undefined();
    let [t, s, n] = [target_start, source_start, count].map(|value| c.number(value));
    binding::copy(c, missing, &[this, target, t, s, n])
}

/// The byte lengths of the source and target of `copy`, which must both be views.
fn copy_views(
    c: &mut Context<'_>,
    this: RootId,
    target: RootId,
) -> Result<(usize, usize), RootedError> {
    ensure_built(
        crate::modules::fs_shared_vm::args::is_view(c, this)?,
        || not_a_buffer(c, this, "source"),
    )?;
    ensure_built(
        crate::modules::fs_shared_vm::args::is_view(c, target)?,
        || not_a_buffer(c, target, "target"),
    )?;
    Ok((length_of(c, this), length_of(c, target)))
}

fn copy_target_start(c: &mut Context<'_>, value: RootId) -> Result<f64, RootedError> {
    if is_undefined(c, value) {
        return Ok(0.0);
    }
    let number = to_integer(c, value, 0.0)?;
    if number < 0.0 {
        return Err(out_of_range(
            c,
            "targetStart",
            ">= 0",
            value,
            Decoration::Shown,
        ));
    }
    Ok(number)
}

fn copy_source_start(
    c: &mut Context<'_>,
    value: RootId,
    source_length: usize,
) -> Result<f64, RootedError> {
    if is_undefined(c, value) {
        return Ok(0.0);
    }
    let number = to_integer(c, value, 0.0)?;
    if number < 0.0 || number > source_length as f64 {
        return Err(out_of_range(
            c,
            "sourceStart",
            &format!(">= 0 && <= {source_length}"),
            value,
            Decoration::Shown,
        ));
    }
    Ok(number)
}

fn copy_source_end(
    c: &mut Context<'_>,
    value: RootId,
    source_length: usize,
) -> Result<f64, RootedError> {
    if is_undefined(c, value) {
        return Ok(source_length as f64);
    }
    let number = to_integer(c, value, 0.0)?;
    if number < 0.0 {
        return Err(out_of_range(
            c,
            "sourceEnd",
            ">= 0",
            value,
            Decoration::Shown,
        ));
    }
    Ok(number)
}

/// `Buffer.copyBytesFrom(view[, offset[, length]])`: the bytes of a typed array's elements.
pub(super) fn copy_view_bytes(
    c: &mut Context<'_>,
    view: RootId,
    offset: RootId,
    length: RootId,
) -> Result<RootId, RootedError> {
    ensure_built(
        c.has_builtin_brand_rooted(view, BuiltinBrand::TypedArray)?,
        || {
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                view,
                "view",
                "an instance of TypedArray",
            )
        },
    )?;
    let elements = get(c, view, "length")?;
    let elements = number_option(c, elements).unwrap_or_default() as usize;
    let Some((start, count)) = element_range(c, (offset, length), elements)? else {
        return zeroed(c, 0);
    };
    let copied = c
        .with_view_bytes_rooted(view, |bytes| {
            let width = bytes.len().checked_div(elements).unwrap_or(1).max(1);
            bytes[start * width..(start + count) * width].to_vec()
        })
        .unwrap_or_default();
    crate::modules::buffer_shared_vm::from_vec(c, copied)
}

/// The `(start, count)` of the elements `copyBytesFrom`'s `offset` and `length` select from a view of
/// `elements`; `None` when the offset is past them.
fn element_range(
    c: &mut Context<'_>,
    (offset, length): (RootId, RootId),
    elements: usize,
) -> Result<Option<(usize, usize)>, RootedError> {
    let start = if is_undefined(c, offset) {
        0
    } else {
        validate_offset(c, offset, "offset", MAX_LENGTH)?
    };
    if start >= elements {
        return Ok(None);
    }
    let count = if is_undefined(c, length) {
        elements - start
    } else {
        validate_offset(c, length, "length", MAX_LENGTH)?.min(elements - start)
    };
    Ok(Some((start, count)))
}

/// `buf.slice([start[, end]])`: a view of the same memory.
pub(crate) fn slice(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let length = length_of(c, this);
    let start = arg(c, args, 0);
    let start = adjust_offset(c, start, length)?;
    let end = arg(c, args, 1);
    let end = if is_undefined(c, end) {
        length
    } else {
        adjust_offset(c, end, length)?
    };
    let count = end.saturating_sub(start);
    let backing = get(c, this, "buffer")?;
    let base = get(c, this, "byteOffset")?;
    let base = number_option(c, base).unwrap_or_default() as usize;
    let offset = c.number((base + start) as f64);
    let count = c.number(count as f64);
    construct_view(c, &[backing, offset, count])
}

/// `buf.indexOf`, `buf.lastIndexOf` and `buf.includes` (`bidirectionalIndexOf`); the data
/// says which.
pub(crate) fn index_of(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let mode = number_option(c, data).unwrap_or_default();
    let (forward, includes) = match mode as u8 {
        SEARCH_LAST => (false, false),
        SEARCH_INCLUDES => (true, true),
        _ => (true, false),
    };
    let found = search(c, this, args, forward)?;
    Ok(if includes {
        c.boolean(found != -1.0)
    } else {
        c.number(found)
    })
}

/// The operands of one search of `buffer`: the needle `value`, the start `offset`, the
/// direction and the end, as the binding takes them.
pub(super) fn search_operands(
    c: &mut Context<'_>,
    buffer: RootId,
    value: RootId,
    offset: RootId,
    encoding: RootId,
    forward: bool,
) -> Result<f64, RootedError> {
    let (offset, encoding) = search_offset_encoding(c, offset, encoding)?;
    let byte_offset = search_byte_offset(c, buffer, offset, forward)?;
    let offset = c.number(byte_offset);
    let direction = c.boolean(forward);
    let end = c.number(length_of(c, buffer) as f64);
    let operands = [buffer, value, offset, direction, end];
    if let Some(number) = number_option(c, value) {
        return search_number(c, operands, number);
    }
    let name = encoding_of(c, encoding)?;
    if c.string_text(value)?.is_some() {
        let Some(name) = name else {
            return Err(unknown_encoding(c, encoding)?);
        };
        let encoding = c.number(search_encoding_id(name) as f64);
        return search_string(c, operands, encoding);
    }
    if is_uint8_array(c, value)? {
        let encoding = c.number(search_encoding_id(name.unwrap_or(DEFAULT_ENCODING)) as f64);
        return search_buffer(c, operands, encoding);
    }
    Err(search_value_error(c, value)?)
}

/// `indexOf` with the argument order of `bidirectionalIndexOf`: when the offset is a
/// string, it is the encoding and the offset is undefined.
fn search_offset_encoding(
    c: &mut Context<'_>,
    offset: RootId,
    encoding: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if c.string_text(offset)?.is_some() {
        return Ok((c.undefined(), offset));
    }
    Ok((offset, encoding))
}

/// The start offset a search begins at: the clamped offset, or the buffer's ends when it is
/// NaN.
fn search_byte_offset(
    c: &mut Context<'_>,
    buffer: RootId,
    offset: RootId,
    forward: bool,
) -> Result<f64, RootedError> {
    let byte_offset = if is_undefined(c, offset) {
        f64::NAN
    } else {
        c.to_number(offset)?
    };
    let byte_offset = byte_offset.clamp(INDEX_OFFSET_MIN, INDEX_OFFSET_MAX);
    if !byte_offset.is_nan() {
        return Ok(byte_offset);
    }
    Ok(if forward {
        0.0
    } else {
        length_of(c, buffer) as f64
    })
}

/// The position of an encoding in `encodingsMap`, which the binding takes as its id.
fn search_encoding_id(name: &str) -> usize {
    ENCODINGS
        .iter()
        .position(|known| *known == name)
        .unwrap_or(1)
}

/// `indexOf` of a number: its low byte.
fn search_number(
    c: &mut Context<'_>,
    operands: [RootId; 5],
    number: f64,
) -> Result<f64, RootedError> {
    let [buffer, _, offset, direction, end] = operands;
    let missing = c.undefined();
    let byte = c.number(f64::from((number as i64 as u32) & u32::from(u8::MAX)));
    let result = binding::index_of_number(c, missing, &[buffer, byte, offset, direction, end])?;
    Ok(number_option(c, result).unwrap_or(-1.0))
}

/// `indexOf` of a string in `encoding`.
fn search_string(
    c: &mut Context<'_>,
    operands: [RootId; 5],
    encoding: RootId,
) -> Result<f64, RootedError> {
    let [buffer, value, offset, direction, end] = operands;
    let missing = c.undefined();
    let result = binding::index_of_string(
        c,
        missing,
        &[buffer, value, offset, encoding, direction, end],
    )?;
    Ok(number_option(c, result).unwrap_or(-1.0))
}

/// `indexOf` of a Buffer or Uint8Array in `encoding`.
fn search_buffer(
    c: &mut Context<'_>,
    operands: [RootId; 5],
    encoding: RootId,
) -> Result<f64, RootedError> {
    let [buffer, value, offset, direction, end] = operands;
    let missing = c.undefined();
    let result = binding::index_of_buffer(
        c,
        missing,
        &[buffer, value, offset, encoding, direction, end],
    )?;
    Ok(number_option(c, result).unwrap_or(-1.0))
}

/// The TypeError an `indexOf` needle of any other type throws.
fn search_value_error(c: &mut Context<'_>, value: RootId) -> Result<RootedError, RootedError> {
    crate::modules::util_shared_vm::argument_type_error_with_expected(
        c,
        value,
        "value",
        "one of type number or string or an instance of Buffer or Uint8Array",
    )
}

/// `buf.swap16()`, `swap32()`, `swap64()`; the data is the unit width in bytes.
pub(crate) fn swap(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let width = number_option(c, data).unwrap_or(SWAP_UNIT_WIDTH) as usize;
    let length = length_of(c, this);
    if !length.is_multiple_of(width) {
        let error = c.range_error_rooted(&format!(
            "Buffer size must be a multiple of {}-bits",
            width * u8::BITS as usize
        ))?;
        return Err(throw_with_code(
            c,
            error,
            crate::modules::codes::INVALID_BUFFER_SIZE.as_str(),
        ));
    }
    c.with_buffer_bytes_mut_rooted(this, |bytes| {
        bytes.chunks_exact_mut(width).for_each(<[u8]>::reverse)
    });
    Ok(this)
}
