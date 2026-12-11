//! The pull side: `read(n)`, the buffer's `howMuchToRead`, and `fromList` taking bytes,
//! characters or objects from the front of the buffer.

use super::*;

/// The largest `read(n)` a stream raises its high water mark to (1 GiB).
const MAX_HIGH_WATER_MARK: f64 = (1u64 << 30) as f64;
/// Consumed entries a buffer keeps before compacting its front.
const BUFFER_COMPACTION_INDEX: f64 = 1024.0;

/// `computeNewHighWaterMark(n)`: the next power of two, at most 1 GiB.
fn new_high_water_mark(c: &mut Context<'_>, n: f64) -> Result<f64, RootedError> {
    if n > MAX_HIGH_WATER_MARK {
        let value = c.number(n);
        let received = crate::modules::util_shared_vm::range_error_received(c, value)?;
        let error = c.range_error_rooted(&format!(
            "The value of \"size\" is out of range. It must be <= 1GiB. Received {received}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_range_error(
            c,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        return Err(c.throw(error));
    }
    Ok(f64::from((n as u32).next_power_of_two()))
}

/// `howMuchToRead(n, state)`.
pub(super) fn how_much_to_read(
    c: &mut Context<'_>,
    n: f64,
    state: RootId,
) -> Result<f64, RootedError> {
    let field = bits(c, state)?;
    let length = number(c, state, "length")?;
    if n <= 0.0 || (length == 0.0 && field & ENDED != 0) {
        return Ok(0.0);
    }
    if field & state::OBJECT_MODE != 0 {
        return Ok(1.0);
    }
    if n.is_nan() {
        return nan_request(c, state, field, length);
    }
    if n <= length {
        return Ok(n);
    }
    Ok(if field & ENDED != 0 { length } else { 0.0 })
}

/// A request for "as much as suits" (`NaN`): without a decoder, and while flowing, the first
/// buffered chunk alone; otherwise the whole buffer.
fn nan_request(
    c: &mut Context<'_>,
    state: RootId,
    field: u32,
    length: f64,
) -> Result<f64, RootedError> {
    if (field & DECODER == 0 || field & FLOWING != 0) && length != 0.0 {
        let buffer = get(c, state, "buffer")?;
        let index = number(c, state, "bufferIndex")?;
        let first = get(c, buffer, &(index as u64).to_string())?;
        return length_of(c, first);
    }
    Ok(length)
}

/// `NumberParseInt(String(value), 10)`.
fn parse_int(text: &str) -> f64 {
    let text = text.trim_start_matches(quench_runtime::staged::is_ecma_whitespace_char);
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let digits: String = digits.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<f64>() {
        Ok(value) if negative => -value,
        Ok(value) => value,
        Err(_) => f64::NAN,
    }
}

pub(crate) fn read(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let requested = arg(c, args, 0);
    let n = if is_undefined(c, requested) {
        f64::NAN
    } else {
        match c
            .rooted_value(requested)
            .and_then(|value| value.as_number())
        {
            Some(number) if number.is_finite() && number.fract() == 0.0 => number,
            _ => {
                let text = c.to_string(requested)?;
                parse_int(&text)
            }
        }
    };
    read_count(c, this, n)
}

/// `Readable.prototype.read(n)` for a numeric `n` (`NaN`: as much as suits the mode).
pub(crate) fn read_count(c: &mut Context<'_>, stream: RootId, n: f64) -> Outcome {
    let state = state_of(c, stream)?;
    raise_high_water_mark(c, state, n)?;
    if n != 0.0 {
        change(c, state, 0, EMITTED_READABLE)?;
    }
    if answer_zero_request(c, stream, state, n)? {
        return Ok(c.null());
    }
    let original = n;
    let mut want = how_much_to_read(c, n, state)?;
    if want == 0.0 && state::has(c, state, ENDED)? {
        if number(c, state, "length")? == 0.0 {
            end_readable(c, stream)?;
        }
        return Ok(c.null());
    }
    want = refill(c, stream, state, want, original)?;
    let chunk = if want > 0.0 {
        from_list(c, want, state)?
    } else {
        c.null()
    };
    settle_read(c, stream, state, chunk, want, original)?;
    if !is_null(c, chunk) && bits(c, state)? & (state::ERROR_EMITTED | state::CLOSE_EMITTED) == 0 {
        change(c, state, DATA_EMITTED, 0)?;
        emit(c, stream, "data", &[chunk])?;
    }
    Ok(chunk)
}

/// `if (n > state.highWaterMark) state.highWaterMark = computeNewHighWaterMark(n)`.
fn raise_high_water_mark(c: &mut Context<'_>, state: RootId, n: f64) -> Result<(), RootedError> {
    if n > number(c, state, "highWaterMark")? {
        let mark = new_high_water_mark(c, n)?;
        put_number(c, state, "highWaterMark", mark)?;
    }
    Ok(())
}

/// A zero-length request answered from the buffer's state: a `readable` event, or the end.
/// Returns whether it answered.
fn answer_zero_request(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    n: f64,
) -> Result<bool, RootedError> {
    let field = bits(c, state)?;
    let length = number(c, state, "length")?;
    let mark = number(c, state, "highWaterMark")?;
    let full = if mark != 0.0 {
        length >= mark
    } else {
        length > 0.0
    };
    if n != 0.0 || field & NEED_READABLE == 0 || !(full || field & ENDED != 0) {
        return Ok(false);
    }
    if length == 0.0 && field & ENDED != 0 {
        end_readable(c, stream)?;
    } else {
        emit_readable(c, stream)?;
    }
    Ok(true)
}

/// Asks `_read` for more when the buffer runs low, and returns the request's `n` as the
/// refill leaves it.
fn refill(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    n: f64,
    original: f64,
) -> Result<f64, RootedError> {
    let field = bits(c, state)?;
    let length = number(c, state, "length")?;
    let mark = number(c, state, "highWaterMark")?;
    let wanted = field & NEED_READABLE != 0 || length == 0.0 || length - n < mark;
    if !wanted
        || field & (READING | ENDED | state::DESTROYED | state::ERRORED | state::CONSTRUCTED)
            != state::CONSTRUCTED
    {
        return Ok(n);
    }
    change(
        c,
        state,
        READING | SYNC | if length == 0.0 { NEED_READABLE } else { 0 },
        0,
    )?;
    let size = c.number(mark);
    let result = call_method(c, stream, "_read", &[size]);
    if let Err(thrown) = super::super::attempt(result)? {
        error_or_destroy(c, stream, thrown, false)?;
    }
    let field = change(c, state, 0, SYNC)?;
    if field & READING == 0 {
        return how_much_to_read(c, original, state);
    }
    Ok(n)
}

/// Books the read's chunk out of the buffer (none when the read came up empty), and ends
/// the stream once a drained buffer meets its end. Returns nothing: the request's `n` is
/// only read by the end check, which is `nOrig !== n` on the settled `n`.
fn settle_read(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
    n: f64,
    original: f64,
) -> Result<(), RootedError> {
    let mut n = n;
    if is_null(c, chunk) {
        if number(c, state, "length")? <= number(c, state, "highWaterMark")? {
            change(c, state, NEED_READABLE, 0)?;
        }
        n = 0.0;
    } else {
        let length = number(c, state, "length")?;
        put_number(c, state, "length", length - n)?;
        clear_await_drain(c, state)?;
    }
    if number(c, state, "length")? == 0.0 {
        let field = bits(c, state)?;
        if field & ENDED == 0 {
            change(c, state, NEED_READABLE, 0)?;
        }
        // `nOrig !== n`: a NaN request never matches.
        if original != n && field & ENDED != 0 {
            end_readable(c, stream)?;
        }
    }
    Ok(())
}

/// The entry at `index` of a buffer.
fn buffer_entry(c: &mut Context<'_>, buffer: RootId, index: f64) -> Outcome {
    get(c, buffer, &(index as u64).to_string())
}

/// Clears the entry at `index` of a buffer, or stores `value` in it.
fn set_buffer_entry(
    c: &mut Context<'_>,
    buffer: RootId,
    index: f64,
    value: RootId,
) -> Result<(), RootedError> {
    put(c, buffer, &(index as u64).to_string(), value)
}

/// `fromList(n, state)`: take `n` bytes or characters (one object in object mode) from
/// the front of the buffer.
fn from_list(c: &mut Context<'_>, n: f64, state: RootId) -> Outcome {
    if number(c, state, "length")? == 0.0 {
        return Ok(c.null());
    }
    let field = bits(c, state)?;
    let decoding = field & DECODER != 0;
    let buffer = get(c, state, "buffer")?;
    let mut index = number(c, state, "bufferIndex")?;
    let length = number(c, buffer, "length")?;
    let total = number(c, state, "length")?;
    let result = if field & state::OBJECT_MODE != 0 {
        take_entry(c, buffer, &mut index)?
    } else if n == 0.0 || n.is_nan() || n >= total {
        take_all(c, buffer, &mut index, length, total, decoding)?
    } else {
        take_some(c, buffer, &mut index, length, n, decoding)?
    };
    settle_buffer(c, state, buffer, index, length)?;
    Ok(result)
}

/// The entry at the front of the buffer, taken whole: cleared, and the front moved past it.
fn take_entry(c: &mut Context<'_>, buffer: RootId, index: &mut f64) -> Outcome {
    let entry = buffer_entry(c, buffer, *index)?;
    let null = c.null();
    set_buffer_entry(c, buffer, *index, null)?;
    *index += 1.0;
    Ok(entry)
}

/// Takes every remaining entry: the text of a decoding buffer, else its bytes, padded to
/// `total`.
fn take_all(
    c: &mut Context<'_>,
    buffer: RootId,
    index: &mut f64,
    length: f64,
    total: f64,
    decoding: bool,
) -> Outcome {
    if decoding {
        return take_text_all(c, buffer, index, length);
    }
    if length - *index == 0.0 {
        return crate::modules::buffer_shared_vm::from_vec(c, Vec::new());
    }
    if length - *index == 1.0 {
        return take_entry(c, buffer, index);
    }
    take_bytes_all(c, buffer, index, length, total)
}

/// Every remaining entry of a decoding buffer, as one string.
fn take_text_all(c: &mut Context<'_>, buffer: RootId, index: &mut f64, length: f64) -> Outcome {
    let mut units = Vec::new();
    while *index < length {
        let entry = buffer_entry(c, buffer, *index)?;
        units.extend(c.to_string_code_units(entry)?);
        let null = c.null();
        set_buffer_entry(c, buffer, *index, null)?;
        *index += 1.0;
    }
    Ok(c.string_units_rooted(&units))
}

/// Every remaining entry of a byte buffer, as one Buffer of `total` bytes.
fn take_bytes_all(
    c: &mut Context<'_>,
    buffer: RootId,
    index: &mut f64,
    length: f64,
    total: f64,
) -> Outcome {
    let mut bytes = Vec::with_capacity(total as usize);
    while *index < length {
        let entry = buffer_entry(c, buffer, *index)?;
        bytes.extend(view_bytes(c, entry));
        let null = c.null();
        set_buffer_entry(c, buffer, *index, null)?;
        *index += 1.0;
    }
    bytes.resize(total as usize, 0);
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

/// The first `n` units of a buffer whose first entry is longer than `n`'s head, or whose
/// entries run past it.
fn take_some(
    c: &mut Context<'_>,
    buffer: RootId,
    index: &mut f64,
    length: f64,
    n: f64,
    decoding: bool,
) -> Outcome {
    let first = buffer_entry(c, buffer, *index)?;
    let first_length = length_of(c, first)?;
    if n < first_length {
        let zero = c.number(0.0);
        let count = c.number(n);
        let result = call_method(c, first, "slice", &[zero, count])?;
        let rest = call_method(c, first, "slice", &[count])?;
        set_buffer_entry(c, buffer, *index, rest)?;
        return Ok(result);
    }
    if n == first_length {
        let null = c.null();
        set_buffer_entry(c, buffer, *index, null)?;
        *index += 1.0;
        return Ok(first);
    }
    if decoding {
        take_text_some(c, buffer, index, length, n)
    } else {
        take_bytes_some(c, buffer, index, length, n)
    }
}

/// `n` units of a decoding buffer, as one string; the entry the count ends in keeps its tail.
fn take_text_some(
    c: &mut Context<'_>,
    buffer: RootId,
    index: &mut f64,
    length: f64,
    n: f64,
) -> Outcome {
    let mut units = Vec::new();
    let mut remaining = n;
    while *index < length {
        let text = buffer_entry(c, buffer, *index)?;
        let size = length_of(c, text)?;
        if remaining > size {
            units.extend(c.to_string_code_units(text)?);
            remaining -= size;
            let null = c.null();
            set_buffer_entry(c, buffer, *index, null)?;
            *index += 1.0;
            continue;
        }
        if remaining == size {
            units.extend(c.to_string_code_units(text)?);
            let null = c.null();
            set_buffer_entry(c, buffer, *index, null)?;
            *index += 1.0;
        } else {
            let zero = c.number(0.0);
            let count = c.number(remaining);
            let head = call_method(c, text, "slice", &[zero, count])?;
            units.extend(c.to_string_code_units(head)?);
            let rest = call_method(c, text, "slice", &[count])?;
            set_buffer_entry(c, buffer, *index, rest)?;
        }
        break;
    }
    Ok(c.string_units_rooted(&units))
}

/// `n` bytes of a byte buffer, as one Buffer; the entry the count ends in keeps its tail.
fn take_bytes_some(
    c: &mut Context<'_>,
    buffer: RootId,
    index: &mut f64,
    length: f64,
    n: f64,
) -> Outcome {
    let mut bytes = Vec::with_capacity(n as usize);
    let mut remaining = n;
    while *index < length {
        let data = buffer_entry(c, buffer, *index)?;
        let size = length_of(c, data)?;
        if remaining > size {
            bytes.extend(view_bytes(c, data));
            remaining -= size;
            let null = c.null();
            set_buffer_entry(c, buffer, *index, null)?;
            *index += 1.0;
            continue;
        }
        let data_bytes = view_bytes(c, data);
        bytes.extend_from_slice(&data_bytes[..remaining as usize]);
        if remaining == size {
            let null = c.null();
            set_buffer_entry(c, buffer, *index, null)?;
            *index += 1.0;
        } else {
            let rest = buffer_window(c, data, remaining, size - remaining)?;
            set_buffer_entry(c, buffer, *index, rest)?;
        }
        break;
    }
    bytes.resize(n as usize, 0);
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

/// Once a take has moved the front: an emptied buffer restarts, a long-consumed one is
/// compacted, and otherwise the front index is kept.
fn settle_buffer(
    c: &mut Context<'_>,
    state: RootId,
    buffer: RootId,
    index: f64,
    length: f64,
) -> Result<(), RootedError> {
    if index == length {
        put_number(c, buffer, "length", 0.0)?;
        put_number(c, state, "bufferIndex", 0.0)?;
    } else if index > BUFFER_COMPACTION_INDEX {
        let zero = c.number(0.0);
        let count = c.number(index);
        call_method(c, buffer, "splice", &[zero, count])?;
        put_number(c, state, "bufferIndex", 0.0)?;
    } else {
        put_number(c, state, "bufferIndex", index)?;
    }
    Ok(())
}

/// `Readable._fromList(n, state)`.
pub(crate) fn from_list_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (n, state) = (arg(c, args, 0), arg(c, args, 1));
    let n = c.to_number(n)?;
    from_list(c, n, state)
}
