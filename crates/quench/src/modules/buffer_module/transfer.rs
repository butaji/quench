//! Moving text in and out of a Buffer: `fill`, `write`, `toString` and the `*Write` and
//! `*Slice` encoding methods, and `toJSON`.
use super::*;
use crate::modules::buffer_binding_shared_vm::FILL_INVALID_VALUE;
use crate::modules::buffer_binding_shared_vm::writable_prefix;
use crate::modules::js::number_option;

/// The lowest code unit a one-character `fill` string keeps its byte value for, as ASCII.
const FILL_ASCII_LIMIT: u16 = 0x80;

/// `_fill(buf, value, offset, end, encoding)`.
pub(super) fn fill_buffer(
    c: &mut Context<'_>,
    buffer: RootId,
    value: RootId,
    offset: RootId,
    end: RootId,
    encoding: RootId,
    checked: bool,
) -> Result<RootId, RootedError> {
    let length = length_of(c, buffer);
    let (value, offset, end, text_encoding) =
        match fill_text(c, value, offset, end, encoding, length)? {
            Some((value, offset, end, name)) => (value, offset, end, Some(name)),
            None => (value, offset, end, None),
        };
    let Some((start, stop)) = fill_range(c, offset, end, length)? else {
        return Ok(buffer);
    };
    if checked && stop > length {
        return Err(out_of_bounds(c, None)?);
    }
    if let Some(number) = number_option(c, value) {
        return fill_number(c, buffer, number, start, stop, length);
    }
    fill_binding(c, buffer, value, start, stop, text_encoding)
}

/// `fill` of a string value: the value to fill with, the offset and end, and the encoding.
/// `None` when the value is not a string.
fn fill_text(
    c: &mut Context<'_>,
    value: RootId,
    offset: RootId,
    end: RootId,
    encoding: RootId,
    length: usize,
) -> Result<Option<(RootId, RootId, RootId, &'static str)>, RootedError> {
    let Some(units) = c.string_code_units(value)? else {
        return Ok(None);
    };
    let (offset, end, encoding) = fill_text_arguments(c, offset, end, encoding, length)?;
    let name = fill_encoding(c, encoding)?;
    let value = fill_text_value(c, &units, name, value);
    Ok(Some((value, offset, end, name)))
}

/// The offset, end and encoding a string `fill` reads: its encoding may stand in for the
/// offset or the end, and an omitted end is the buffer's length.
fn fill_text_arguments(
    c: &mut Context<'_>,
    offset: RootId,
    end: RootId,
    encoding: RootId,
    length: usize,
) -> Result<(RootId, RootId, RootId), RootedError> {
    if is_undefined(c, offset) || c.string_text(offset)?.is_some() {
        let zero = c.number(0.0);
        let whole = c.number(length as f64);
        return Ok((zero, whole, offset));
    }
    if c.string_text(end)?.is_some() {
        let whole = c.number(length as f64);
        return Ok((offset, whole, end));
    }
    Ok((offset, end, encoding))
}

/// The encoding `fill` writes a string in, or the error for an unknown one.
fn fill_encoding(c: &mut Context<'_>, encoding: RootId) -> Result<&'static str, RootedError> {
    match encoding_of(c, encoding)? {
        Some(name) => Ok(name),
        None => {
            if c.string_text(encoding)?.is_none() {
                return Err(crate::modules::util_shared_vm::argument_type_error(
                    c, encoding, "encoding", "string",
                )?);
            }
            Err(unknown_encoding(c, encoding)?)
        }
    }
}

/// The value `fill` repeats for a one- or zero-unit string: a byte, or the value itself.
fn fill_text_value(c: &mut Context<'_>, units: &[u16], name: &str, value: RootId) -> RootId {
    match (units.len(), name) {
        (0, _) => c.number(0.0),
        (1, "utf8") if units[0] < FILL_ASCII_LIMIT => c.number(f64::from(units[0])),
        (1, "latin1") => c.number(f64::from(units[0])),
        _ => value,
    }
}

/// The `[start, stop)` range `fill` writes, or `None` when it is empty.
fn fill_range(
    c: &mut Context<'_>,
    offset: RootId,
    end: RootId,
    length: usize,
) -> Result<Option<(usize, usize)>, RootedError> {
    if is_undefined(c, offset) {
        return Ok(Some((0, length)));
    }
    let start = validate_offset(c, offset, "offset", MAX_LENGTH)?;
    let stop = if is_undefined(c, end) {
        length
    } else {
        validate_offset(c, end, "end", length as f64)?
    };
    Ok((start < stop).then_some((start, stop)))
}

/// `fill` with a number: its low byte over `[start, stop)`.
fn fill_number(
    c: &mut Context<'_>,
    buffer: RootId,
    number: f64,
    start: usize,
    stop: usize,
    length: usize,
) -> Result<RootId, RootedError> {
    if start > stop || stop > length {
        return Err(out_of_bounds(c, None)?);
    }
    let byte = (number as i64 & i64::from(u8::MAX)) as u8;
    c.with_buffer_bytes_mut_rooted(buffer, |bytes| bytes[start..stop].fill(byte));
    Ok(buffer)
}

/// `fill` through the binding, which encodes a string value and reports its failures.
fn fill_binding(
    c: &mut Context<'_>,
    buffer: RootId,
    value: RootId,
    start: usize,
    stop: usize,
    text_encoding: Option<&'static str>,
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let start_value = c.number(start as f64);
    let stop_value = c.number(stop as f64);
    let encoding_value = c.string_rooted(text_encoding.unwrap_or(DEFAULT_ENCODING));
    let result = binding::fill(
        c,
        missing,
        &[buffer, value, start_value, stop_value, encoding_value],
    )?;
    match number_option(c, result) {
        Some(FILL_INVALID_VALUE) => Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            "value",
            "is invalid",
        )?),
        Some(code) if code < 0.0 => Err(out_of_bounds(c, None)?),
        _ => Ok(buffer),
    }
}

/// `buf.write(string[, offset[, length]][, encoding])`'s operands, as the method reads them.
pub(super) fn write_string(
    c: &mut Context<'_>,
    this: RootId,
    string: RootId,
    offset: RootId,
    count: RootId,
    encoding: RootId,
) -> Result<RootId, RootedError> {
    let Some(units) = c.string_code_units(string)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, string, "string", "string",
        )?);
    };
    let length = length_of(c, this);
    let (start, count, encoding) = write_range(c, length, offset, count, encoding)?;
    let written = write_units(c, this, &units, start, count, encoding);
    Ok(c.number(written as f64))
}

/// The `(start, count, encoding)` a `write` writes: its offset, its length and its encoding.
fn write_range(
    c: &mut Context<'_>,
    length: usize,
    offset: RootId,
    count: RootId,
    encoding: RootId,
) -> Result<(usize, usize, &'static str), RootedError> {
    if is_undefined(c, offset) {
        return Ok((0, length, DEFAULT_ENCODING));
    }
    if is_undefined(c, count) && c.string_text(offset)?.is_some() {
        return Ok((0, length, required_encoding(c, offset)?));
    }
    let start = validate_offset(c, offset, "offset", length as f64)?;
    let remaining = length - start;
    let (count, encoding) = write_count(c, count, encoding, length, remaining)?;
    Ok((start, count, encoding))
}

/// The count and encoding of a `write` whose offset has been checked; `remaining` is what
/// the buffer holds past the offset.
fn write_count(
    c: &mut Context<'_>,
    count: RootId,
    encoding: RootId,
    length: usize,
    remaining: usize,
) -> Result<(usize, &'static str), RootedError> {
    if is_undefined(c, count) {
        return Ok((remaining, required_encoding(c, encoding)?));
    }
    if c.string_text(count)?.is_some() {
        return Ok((remaining, required_encoding(c, count)?));
    }
    let count = validate_offset(c, count, "length", length as f64)?.min(remaining);
    Ok((count, required_encoding(c, encoding)?))
}

/// Writes the bytes `units` encode to, as many whole characters as fit in `count` bytes at
/// `start`; the bytes written.
fn write_units(
    c: &mut Context<'_>,
    view: RootId,
    units: &[u16],
    start: usize,
    count: usize,
    encoding: &str,
) -> usize {
    let encoded = codec::encode_units(units, encoding);
    let written = writable_prefix(&encoded, encoding, count);
    c.with_buffer_bytes_mut_rooted(view, |bytes| {
        let end = (start + written).min(bytes.len());
        bytes[start..end].copy_from_slice(&encoded[..end - start]);
        end - start
    })
    .unwrap_or_default()
}

/// The encoding an `encodingsMap` method was made for, from its host data.
pub(super) fn encoding_data(c: &mut Context<'_>) -> Result<&'static str, RootedError> {
    let data = c.host_function_data()?;
    let encoding = c.string_text(data)?.unwrap_or_default();
    Ok(codec::canonical_encoding(&encoding).unwrap_or(DEFAULT_ENCODING))
}

/// `buf.<encoding>Write(string[, offset[, length]])`'s body for `encoding`.
pub(super) fn encoding_write_units(
    c: &mut Context<'_>,
    this: RootId,
    encoding: &'static str,
    string: RootId,
    offset: RootId,
    count: RootId,
) -> Result<RootId, RootedError> {
    let Some(units) = c.string_code_units(string)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, string, "string", "string",
        )?);
    };
    let length = length_of(c, this);
    let start = encoding_write_offset(c, offset, length)?;
    let count = encoding_write_count(c, count, length, start)?;
    let written = write_units(c, this, &units, start, count, encoding);
    Ok(c.number(written as f64))
}

/// The offset an `*Write` method starts at, within the buffer.
fn encoding_write_offset(
    c: &mut Context<'_>,
    offset: RootId,
    length: usize,
) -> Result<usize, RootedError> {
    let start = if is_undefined(c, offset) {
        0.0
    } else {
        c.to_number(offset)?
    };
    if !(0.0..=length as f64).contains(&start) {
        return Err(out_of_bounds(c, Some("offset"))?);
    }
    Ok(start as usize)
}

/// The byte count an `*Write` method writes, within the buffer past `start`.
fn encoding_write_count(
    c: &mut Context<'_>,
    count: RootId,
    length: usize,
    start: usize,
) -> Result<usize, RootedError> {
    let count = if is_undefined(c, count) {
        (length - start) as f64
    } else {
        c.to_number(count)?
    };
    if !(0.0..=(length - start) as f64).contains(&count) {
        return Err(out_of_bounds(c, Some("length"))?);
    }
    Ok(count as usize)
}

/// `buf.<encoding>Slice(start, end)`.
pub(crate) fn encoding_slice(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let encoding = encoding_data(c)?;
    let bytes = c.view_bytes_rooted(this).unwrap_or_default();
    let (start, end) = encoding_slice_range(c, args, bytes.len())?;
    if start > bytes.len() || end > bytes.len() {
        let error = c.range_error_rooted("Index out of range")?;
        return Err(throw_with_code(
            c,
            error,
            crate::modules::codes::OUT_OF_RANGE.as_str(),
        ));
    }
    binding::decode_bytes(c, &bytes[start..end.max(start)], encoding)
}

/// The `(start, end)` an `*Slice` method reads, each defaulted and clamped to `[0, ..)`.
fn encoding_slice_range(
    c: &mut Context<'_>,
    args: &[RootId],
    length: usize,
) -> Result<(usize, usize), RootedError> {
    let start = arg(c, args, 0);
    let start = if is_undefined(c, start) {
        0
    } else {
        to_integer(c, start, 0.0)?.max(0.0) as usize
    };
    let end = arg(c, args, 1);
    let end = if is_undefined(c, end) {
        length
    } else {
        to_integer(c, end, 0.0)?.max(0.0) as usize
    };
    Ok((start, end))
}

/// `buf.toString`'s decoding of `bytes` from `start` to `end` under `encoding`; an empty
/// range is the empty string, and an omitted encoding is the default one.
pub(super) fn decode_range(
    c: &mut Context<'_>,
    bytes: &[u8],
    start: RootId,
    end: RootId,
    encoding: RootId,
) -> Result<RootId, RootedError> {
    let length = bytes.len();
    let Some(start) = string_start(c, start, length)? else {
        return Ok(c.string_rooted(""));
    };
    let end = string_end(c, end, length)?;
    if end <= start {
        return Ok(c.string_rooted(""));
    }
    if is_undefined(c, encoding) {
        return binding::decode_bytes(c, &bytes[start..end], DEFAULT_ENCODING);
    }
    // `getEncodingOps` coerces the encoding (`encoding += ''`); no name is no encoding.
    let name = c.to_string(encoding)?;
    match codec::canonical_encoding(&name) {
        Some(encoding) => binding::decode_bytes(c, &bytes[start..end], encoding),
        None => {
            let name = c.string_rooted(&name);
            Err(unknown_encoding(c, name)?)
        }
    }
}

/// `toString`'s start: `None` when it lies past the end, so the string is empty.
fn string_start(
    c: &mut Context<'_>,
    start: RootId,
    length: usize,
) -> Result<Option<usize>, RootedError> {
    let start = c.to_number(start)?;
    Ok(if start <= 0.0 {
        Some(0)
    } else if start >= length as f64 {
        None
    } else if start.is_nan() {
        Some(0)
    } else {
        Some(start.trunc() as usize)
    })
}

/// `toString`'s end, clamped to the buffer.
fn string_end(c: &mut Context<'_>, end: RootId, length: usize) -> Result<usize, RootedError> {
    if is_undefined(c, end) {
        return Ok(length);
    }
    let end = c.to_number(end)?;
    Ok(if end > length as f64 {
        length
    } else if end.is_nan() || end <= 0.0 {
        0
    } else {
        end.trunc() as usize
    })
}

/// `buf.toJSON()`.
pub(crate) fn to_json(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let bytes = c.view_bytes_rooted(this).unwrap_or_default();
    let values: Vec<RootId> = bytes
        .iter()
        .map(|byte| c.number(f64::from(*byte)))
        .collect();
    let data = c.array_rooted(&values)?;
    let record = c.object_rooted()?;
    let kind = c.string_rooted("Buffer");
    c.assign_named_property_rooted(record, "type", kind)?;
    c.assign_named_property_rooted(record, "data", data)?;
    Ok(record)
}
