//! The text steps of `TextEncoderStream` and `TextDecoderStream`
//! (`lib/internal/webstreams/encoding.js`): a UTF-16 lead surrogate waits for its trail across
//! chunks, and unpaired units become U+FFFD.

use std::ops::RangeInclusive;

use super::super::transform::controller_enqueue;
use super::super::{get, is_undefined, literal, put, slots, throw, Context, Outcome, WebError};
use super::field::{HANDLE, PENDING};
use quench_runtime::RootId;

/// U+FFFD REPLACEMENT CHARACTER, as a code unit and as UTF-8.
const REPLACEMENT: u16 = 0xFFFD;
const REPLACEMENT_UTF8: [u8; 3] = [0xEF, 0xBF, 0xBD];

/// The UTF-16 lead (high) surrogate code units.
const HIGH_SURROGATES: RangeInclusive<u16> = 0xD800..=0xDBFF;
/// The UTF-16 trail (low) surrogate code units.
const LOW_SURROGATES: RangeInclusive<u16> = 0xDC00..=0xDFFF;

fn is_high_surrogate(unit: u16) -> bool {
    HIGH_SURROGATES.contains(&unit)
}

fn is_low_surrogate(unit: u16) -> bool {
    LOW_SURROGATES.contains(&unit)
}

/// The well-formed units of `text` after the `pending` lead surrogate: a lead that ends the chunk
/// stays in `pending` for the next one, and every unpaired unit becomes U+FFFD.
fn well_formed_units(text: Vec<u16>, pending: &mut Option<u16>) -> Vec<u16> {
    let mut units = Vec::with_capacity(text.len() + 1);
    for unit in text {
        if let Some(high) = pending.take() {
            if is_low_surrogate(unit) {
                units.push(high);
                units.push(unit);
                continue;
            }
            units.push(REPLACEMENT);
        }
        if is_high_surrogate(unit) {
            *pending = Some(unit);
        } else if is_low_surrogate(unit) {
            units.push(REPLACEMENT);
        } else {
            units.push(unit);
        }
    }
    units
}

/// The encoder transform's chunk steps: well-formed UTF-16 across chunk boundaries.
pub(super) fn encode(
    c: &mut Context<'_>,
    state: RootId,
    chunk: RootId,
    controller: RootId,
) -> Outcome {
    let text = c.to_string_code_units(chunk)?;
    let pending = get(c, state, PENDING)?;
    let mut pending = c
        .rooted_value(pending)
        .and_then(|value| value.as_number())
        .map(|unit| unit as u16);
    let units = well_formed_units(text, &mut pending);
    let pending = match pending {
        Some(unit) => c.number(f64::from(unit)),
        None => c.undefined(),
    };
    put(c, state, PENDING, pending)?;
    if !units.is_empty() {
        let bytes = String::from_utf16_lossy(&units).into_bytes();
        let value = c.uint8_array_from_rooted(bytes)?;
        let controller = slots(c, controller)?;
        controller_enqueue(c, controller, value)?;
    }
    Ok(c.undefined())
}

pub(super) fn encode_flush(c: &mut Context<'_>, state: RootId, controller: RootId) -> Outcome {
    let pending = get(c, state, PENDING)?;
    if !is_undefined(c, pending) {
        let value = c.uint8_array_rooted(&REPLACEMENT_UTF8)?;
        let controller = slots(c, controller)?;
        controller_enqueue(c, controller, value)?;
    }
    Ok(c.undefined())
}

pub(super) fn decode(
    c: &mut Context<'_>,
    state: RootId,
    chunk: RootId,
    controller: RootId,
) -> Outcome {
    if is_undefined(c, chunk) {
        return Err(throw(c, WebError::ArgType("chunk", "string", chunk)));
    }
    let handle = get(c, state, HANDLE)?;
    let decode = get(c, handle, "decode")?;
    let options = literal(c, &[], &[])?;
    let yes = c.boolean(true);
    put(c, options, "stream", yes)?;
    let value = c.call_rooted(decode, handle, &[chunk, options])?;
    if c.truthy_rooted(value)? {
        let controller = slots(c, controller)?;
        controller_enqueue(c, controller, value)?;
    }
    Ok(c.undefined())
}

pub(super) fn decode_flush(c: &mut Context<'_>, state: RootId, controller: RootId) -> Outcome {
    let handle = get(c, state, HANDLE)?;
    let decode = get(c, handle, "decode")?;
    let value = c.call_rooted(decode, handle, &[])?;
    let controller_state = slots(c, controller)?;
    if c.truthy_rooted(value)? {
        controller_enqueue(c, controller_state, value)?;
    }
    let terminate = get(c, controller, "terminate")?;
    c.call_rooted(terminate, controller, &[])?;
    Ok(c.undefined())
}
