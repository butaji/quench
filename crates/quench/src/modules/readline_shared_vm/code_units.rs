//! UTF-8 decoding of input chunks and the code unit and column helpers.

use super::{SUPPLEMENTARY_PLANE, units_of};
use crate::modules::js::{Context, Outcome, is_string};
use crate::modules::string_decoder_codec::{DecoderState, ENCODINGS, Layout};
use quench_runtime::{RootId, RootedError};

/// A UTF-8 `StringDecoder` state, as the bytes the shared codec keeps.
pub(super) fn utf8_decoder(c: &mut Context<'_>) -> Outcome {
    let mut state = vec![0; Layout::SIZE];
    state[Layout::ENCODING] = ENCODINGS
        .iter()
        .position(|name| *name == "utf8")
        .unwrap_or_default() as u8;
    c.uint8_array_from_rooted(state)
}

/// `decoder.write(chunk)`: a string chunk as it is, a buffer's complete characters.
pub(super) fn decode_chunk(
    c: &mut Context<'_>,
    decoder: RootId,
    chunk: RootId,
) -> Result<Vec<u16>, RootedError> {
    if is_string(c, chunk) {
        return units_of(c, chunk);
    }
    let Some(bytes) = c.view_bytes_rooted(chunk) else {
        return units_of(c, chunk);
    };
    let state = c
        .view_bytes_rooted(decoder)
        .and_then(|state| DecoderState::from_bytes(&state));
    let Some(mut state) = state else {
        return Ok(String::from_utf8_lossy(&bytes).encode_utf16().collect());
    };
    let units = state
        .decode(&bytes)
        .map_err(|_| RootedError::host("readline input line exceeds the string limit"))?;
    c.with_buffer_bytes_mut_rooted(decoder, |target| target.copy_from_slice(&state.0));
    Ok(units)
}

/// The code units of a character outside the Basic Multilingual Plane: a surrogate pair.
pub(super) const SURROGATE_PAIR_UNITS: usize = char::MAX.len_utf16();

/// `charLengthAt(str, i)`: the code units of the character at `index`.
pub(super) fn char_length_at(units: &[u16], index: usize) -> usize {
    if units.len() > index && code_point_at(units, index) >= SUPPLEMENTARY_PLANE {
        SURROGATE_PAIR_UNITS
    } else {
        1
    }
}

/// `charLengthLeft(str, i)`: the code units of the character before `index`.
pub(super) fn char_length_left(units: &[u16], index: usize) -> usize {
    if index == 0 {
        return 0;
    }
    if (index >= SURROGATE_PAIR_UNITS
        && code_point_at(units, index - SURROGATE_PAIR_UNITS) >= SUPPLEMENTARY_PLANE)
        || code_point_at(units, index - 1) >= SUPPLEMENTARY_PLANE
    {
        SURROGATE_PAIR_UNITS
    } else {
        1
    }
}

fn code_point_at(units: &[u16], index: usize) -> u32 {
    char::decode_utf16(units[index..].iter().copied())
        .next()
        .map_or(0, |decoded| {
            decoded.map_or_else(|error| u32::from(error.unpaired_surrogate()), u32::from)
        })
}

/// The columns one character occupies, as `getStringWidth(char, false)` measures it.
#[cfg(quench_icu)]
pub(crate) fn character_width(units: &[u16]) -> u32 {
    crate::modules::text_decoder_icu::string_width(units, false, true)
}

/// The columns a full-width character occupies.
pub(super) const WIDE_COLUMNS: u32 = 2;

/// The code points Node's width table counts as two columns.
#[cfg(not(quench_icu))]
const FULL_WIDTH: &[(u32, u32)] = &[
    (0x1100, 0x115f),
    (0x2329, 0x232a),
    (0x2e80, 0x303e),
    (0x3040, 0x3247),
    (0x3250, 0x4dbf),
    (0x4e00, 0xa4c6),
    (0xa960, 0xa97c),
    (0xac00, 0xd7a3),
    (0xf900, 0xfaff),
    (0xfe10, 0xfe19),
    (0xfe30, 0xfe6b),
    (0xff01, 0xff60),
    (0xffe0, 0xffe6),
    (0x1b000, 0x1b001),
    (0x1f200, 0x1f251),
    (0x1f300, 0x1f64f),
    (0x20000, 0x3fffd),
];

/// The code points Node's width table counts as no columns.
#[cfg(not(quench_icu))]
const ZERO_WIDTH: &[(u32, u32)] = &[
    (0x0, 0x1f),
    (0x7f, 0x9f),
    (0x300, 0x36f),
    (0x200b, 0x200f),
    (0x20d0, 0x20ff),
    (0xfe00, 0xfe0f),
    (0xfe20, 0xfe2f),
    (0xe0100, 0xe01ef),
];

#[cfg(not(quench_icu))]
pub(crate) fn character_width(units: &[u16]) -> u32 {
    let code = code_point_at(units, 0);
    let within = |ranges: &[(u32, u32)]| {
        ranges
            .iter()
            .any(|(low, high)| (*low..=*high).contains(&code))
    };
    if within(FULL_WIDTH) {
        WIDE_COLUMNS
    } else if within(ZERO_WIDTH) {
        0
    } else {
        1
    }
}
