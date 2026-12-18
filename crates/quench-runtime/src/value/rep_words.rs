//! The machine representations of a value as projections of the runtime encoding. A register's word in a
//! representation is the runtime `Value`'s bits read in that representation's own shape: `encode` takes a runtime
//! value's bits to the word (`None` where the representation cannot hold the value) and `decode` takes the word back
//! to the runtime bits (`None` where the word names no runtime value). Tags, absent words, Number rules and boolean
//! bits are the runtime's own (`ValueLayout`, `Value`), so no representation keeps a second encoding.
//!
//! The `Word` representation's object part is the closed world's own allocation domain: an object's address is not
//! derivable from its runtime heap reference (an AOT record is not a runtime heap object), so `encode` gives `None`
//! for a reference and `decode` `None` for an address. Only `null` and `undefined` project onto `Word`.

use super::*;
use crate::staged::proofs::ClosedRep;
use crate::staged::value_encoding::ValueLayout;
use crate::typed_ir::Rep;

/// The `Byte` representation's word of `true`; `false` is 0 (`Value::as_bool`'s `u64::from`).
const BYTE_TRUE: u64 = 1;

/// Conversion between a runtime value and a machine representation.
/// A failed conversion leaves the caller on its checked path.
pub trait WordEncoding: Copy {
    fn encode(self, bits: u64) -> Option<u64>;
    fn decode(self, word: u64) -> Option<u64>;
}

impl WordEncoding for Rep {
    /// The word of the runtime value `bits` in this representation, `None` where the representation cannot hold it.
    fn encode(self, bits: u64) -> Option<u64> {
        let value = Value::from_bits(bits);
        match self {
            Self::Int32 => encode_int32(value),
            Self::Int64 => encode_int64(value),
            Self::Float64 => encode_binary64(value),
            Self::Tagged => Some(bits),
        }
    }

    /// The runtime value's bits of the word `word` in this representation, `None` where no runtime value has it.
    fn decode(self, word: u64) -> Option<u64> {
        match self {
            Self::Int32 => decode_int32(word as i64),
            Self::Int64 => decode_int64(word as i64),
            Self::Float64 => Some(Value::number(f64::from_bits(word)).to_bits()),
            Self::Tagged => Some(word),
        }
    }
}

impl ClosedRep {
    /// The word of the runtime value `bits` in this closed representation, `None` where it cannot hold it.
    pub fn encode(self, bits: u64) -> Option<u64> {
        let value = Value::from_bits(bits);
        match self {
            Self::Int32 => Rep::Int32.encode(bits),
            Self::Float64 => Rep::Float64.encode(bits),
            Self::Optional => encode_optional(value),
            Self::MaybeNumber => encode_maybe_number(value),
            Self::Word => encode_word(value),
            Self::Byte => value.as_bool().map(u64::from),
            Self::MaybeByte => encode_maybe_byte(value),
            Self::Static => None,
        }
    }

    /// The runtime value's bits of the word `word` in this closed representation, `None` where no runtime value has it.
    pub fn decode(self, word: u64) -> Option<u64> {
        match self {
            Self::Int32 => Rep::Int32.decode(word),
            Self::Float64 => Rep::Float64.decode(word),
            Self::Optional => decode_optional(word),
            Self::MaybeNumber => decode_maybe_number(word),
            Self::Word => decode_word(word),
            Self::Byte => (word <= BYTE_TRUE).then(|| Value::boolean(word == BYTE_TRUE).to_bits()),
            Self::MaybeByte => decode_maybe_byte(word),
            Self::Static => None,
        }
    }

    /// The word of `true` in the `MaybeByte` representation: the runtime's own boolean bits, which no absent word is.
    pub fn true_word() -> u64 {
        Value::TRUE.to_bits()
    }

    /// The word of `false` in the `MaybeByte` representation: the runtime's own boolean bits. `true_word` is this word
    /// with the low bit set, so a byte of 0 or 1 ORed into it is its boolean word.
    pub fn false_word() -> u64 {
        Value::FALSE.to_bits()
    }
}

/// A boolean as its runtime bits, and `undefined` or `null` as `Word`'s absent words. The runtime's boolean bits are
/// tagged, so they are no absent word (`NULL_WORD`, `UNDEFINED_WORD`), and a boolean stays what it is in a word.
fn encode_maybe_byte(value: Value) -> Option<u64> {
    if value.as_bool().is_some() {
        Some(value.to_bits())
    } else {
        encode_word(value)
    }
}

fn decode_maybe_byte(word: u64) -> Option<u64> {
    if word == Value::TRUE.to_bits() || word == Value::FALSE.to_bits() {
        Some(word)
    } else {
        decode_word(word)
    }
}

/// An int32 as its sign-extended word; any other value is no int32.
fn encode_int32(value: Value) -> Option<u64> {
    value.as_int().map(|int| i64::from(int) as u64)
}

/// The int32 of the sign-extended word `word`: a word is one when it is a sign-extended int32.
fn decode_int32(word: i64) -> Option<u64> {
    i32::try_from(word).ok().map(|int| Value::integer(int).to_bits())
}

/// The integer bound of an `i64` word: the integers a binary64 holds exactly (`IntRange::EXACT`).
const EXACT_LIMIT: i64 = 1 << f64::MANTISSA_DIGITS;

/// An integer Number within `IntRange::EXACT` as its signed 64-bit word. `-0` and the non-integers are no such
/// integer, and a NaN fails the round trip.
fn encode_int64(value: Value) -> Option<u64> {
    let number = value.as_number()?;
    let int = number as i64;
    let exact = (-EXACT_LIMIT..=EXACT_LIMIT).contains(&int) && int as f64 == number;
    (exact && (int != 0 || number.to_bits() == 0)).then_some(int as u64)
}

/// The Number of the signed 64-bit word `word`, which is an exact integer; `Value::number` stores it as an int32
/// where it is one. Any other word is no such integer.
fn decode_int64(word: i64) -> Option<u64> {
    (-EXACT_LIMIT..=EXACT_LIMIT).contains(&word).then(|| Value::number(word as f64).to_bits())
}

/// A Number as its binary64 bits, the int32s too; any other value is no binary64.
fn encode_binary64(value: Value) -> Option<u64> {
    value.as_number().map(f64::to_bits)
}

/// An int32 or `undefined` or `null` as the int32-or-absent word: the absent constants of `ValueLayout`.
fn encode_optional(value: Value) -> Option<u64> {
    if value.is_undefined() {
        Some(ValueLayout::ABSENT_INT32 as u64)
    } else if value.is_null() {
        Some(ValueLayout::NULL_INT32 as u64)
    } else {
        Rep::Int32.encode(value.to_bits())
    }
}

fn decode_optional(word: u64) -> Option<u64> {
    match word as i64 {
        ValueLayout::ABSENT_INT32 => Some(Value::UNDEFINED.to_bits()),
        ValueLayout::NULL_INT32 => Some(Value::NULL.to_bits()),
        _ => Rep::Int32.decode(word),
    }
}

/// A Number or `undefined` or `null` as the binary64: the absent constants of `ValueLayout`, which no Number's
/// binary64 is.
fn encode_maybe_number(value: Value) -> Option<u64> {
    if value.is_undefined() {
        Some(ValueLayout::UNDEFINED_NUMBER)
    } else if value.is_null() {
        Some(ValueLayout::NULL_NUMBER)
    } else {
        Rep::Float64.encode(value.to_bits())
    }
}

fn decode_maybe_number(word: u64) -> Option<u64> {
    match word {
        ValueLayout::UNDEFINED_NUMBER => Some(Value::UNDEFINED.to_bits()),
        ValueLayout::NULL_NUMBER => Some(Value::NULL.to_bits()),
        _ => Rep::Float64.decode(word),
    }
}

/// `null` and `undefined` as their words among objects and strings; a reference's address is the closed world's own
/// (see the module doc), so it is `None` here.
fn encode_word(value: Value) -> Option<u64> {
    if value.is_null() {
        Some(ValueLayout::NULL_WORD as u64)
    } else if value.is_undefined() {
        Some(ValueLayout::UNDEFINED_WORD as u64)
    } else {
        None
    }
}

fn decode_word(word: u64) -> Option<u64> {
    match word as i64 {
        ValueLayout::NULL_WORD => Some(Value::NULL.to_bits()),
        ValueLayout::UNDEFINED_WORD => Some(Value::UNDEFINED.to_bits()),
        _ => None,
    }
}

#[cfg(test)]
#[path = "rep_words/tests.rs"]
mod tests;
