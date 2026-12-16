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
            Self::Tagged => Rep::Tagged.encode(bits),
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
            Self::Tagged => Rep::Tagged.decode(word),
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
mod tests {
    use super::*;

    /// One value of each kind the representations hold, the NaN as the runtime makes it.
    fn samples() -> [Value; 7] {
        [
            Value::UNDEFINED,
            Value::NULL,
            Value::TRUE,
            Value::integer(5),
            Value::integer(-1),
            Value::number(0.5),
            Value::number(f64::NAN),
        ]
    }

    /// The samples a representation holds, in sample order, given its encoder.
    fn held(encode: impl Fn(u64) -> Option<u64>) -> Vec<Value> {
        samples().into_iter().filter(|value| encode(value.to_bits()).is_some()).collect()
    }

    #[test]
    fn shared_representations_have_identical_words_at_both_depths() {
        for closed in [ClosedRep::Int32, ClosedRep::Float64] {
            let open = closed.open().expect("shared representation");
            for value in samples().into_iter().chain([
                Value::integer(i32::MIN),
                Value::integer(i32::MAX),
                Value::number(-0.0),
                Value::number(f64::INFINITY),
            ]) {
                let bits = value.to_bits();
                assert_eq!(closed.encode(bits), open.encode(bits));
                if let Some(word) = open.encode(bits) {
                    assert_eq!(closed.decode(word), Some(bits));
                    assert_eq!(open.decode(word), Some(bits));
                }
            }
        }
    }

    #[test]
    fn every_held_sample_round_trips() {
        for rep in [Rep::Int32, Rep::Int64, Rep::Float64, Rep::Tagged] {
            for value in held(|bits| rep.encode(bits)) {
                let word = rep.encode(value.to_bits()).unwrap();
                assert_eq!(rep.decode(word), Some(value.to_bits()), "{rep:?} {value:?}");
            }
        }
        let closed = [
            ClosedRep::Int32,
            ClosedRep::Float64,
            ClosedRep::Tagged,
            ClosedRep::Optional,
            ClosedRep::MaybeNumber,
            ClosedRep::Word,
            ClosedRep::Byte,
            ClosedRep::MaybeByte,
        ];
        for rep in closed {
            for value in held(|bits| rep.encode(bits)) {
                let word = rep.encode(value.to_bits()).unwrap();
                assert_eq!(rep.decode(word), Some(value.to_bits()), "{rep:?} {value:?}");
            }
        }
    }

    #[test]
    fn each_representation_holds_exactly_its_values() {
        assert_eq!(held(|bits| Rep::Int32.encode(bits)), [Value::integer(5), Value::integer(-1)]);
        assert_eq!(held(|bits| Rep::Int64.encode(bits)), [Value::integer(5), Value::integer(-1)]);
        assert_eq!(held(|bits| Rep::Tagged.encode(bits)), samples());
        let numbers = [Value::integer(5), Value::integer(-1), Value::number(0.5), Value::number(f64::NAN)];
        assert_eq!(held(|bits| Rep::Float64.encode(bits)), numbers);
        let optional = [Value::UNDEFINED, Value::NULL, Value::integer(5), Value::integer(-1)];
        assert_eq!(held(|bits| ClosedRep::Optional.encode(bits)), optional);
        let absent = [Value::UNDEFINED, Value::NULL];
        assert_eq!(held(|bits| ClosedRep::MaybeNumber.encode(bits)), [absent.as_slice(), numbers.as_slice()].concat());
        assert_eq!(held(|bits| ClosedRep::Word.encode(bits)), [Value::UNDEFINED, Value::NULL]);
        assert_eq!(held(|bits| ClosedRep::Byte.encode(bits)), [Value::TRUE]);
        assert_eq!(held(|bits| ClosedRep::MaybeByte.encode(bits)), [Value::UNDEFINED, Value::NULL, Value::TRUE]);
        assert!(held(|bits| ClosedRep::Static.encode(bits)).is_empty());
    }

    #[test]
    fn absent_words_are_the_layouts_constants() {
        let word = |rep: ClosedRep, value: Value| rep.encode(value.to_bits());
        assert_eq!(word(ClosedRep::Optional, Value::UNDEFINED), Some(ValueLayout::ABSENT_INT32 as u64));
        assert_eq!(word(ClosedRep::Optional, Value::NULL), Some(ValueLayout::NULL_INT32 as u64));
        assert_eq!(word(ClosedRep::MaybeNumber, Value::UNDEFINED), Some(ValueLayout::UNDEFINED_NUMBER));
        assert_eq!(word(ClosedRep::MaybeNumber, Value::NULL), Some(ValueLayout::NULL_NUMBER));
        assert_eq!(word(ClosedRep::Word, Value::NULL), Some(ValueLayout::NULL_WORD as u64));
        assert_eq!(word(ClosedRep::Word, Value::UNDEFINED), Some(ValueLayout::UNDEFINED_WORD as u64));
    }

    #[test]
    fn encode_is_none_where_a_representation_cannot_hold_the_value() {
        assert_eq!(Rep::Int32.encode(Value::number(0.5).to_bits()), None);
        assert_eq!(Rep::Int32.encode(Value::number(f64::NAN).to_bits()), None);
        assert_eq!(ClosedRep::Optional.encode(Value::number(0.5).to_bits()), None);
        assert_eq!(ClosedRep::Float64.encode(Value::UNDEFINED.to_bits()), None);
        assert_eq!(ClosedRep::Float64.encode(Value::TRUE.to_bits()), None);
        assert_eq!(ClosedRep::Word.encode(Value::TRUE.to_bits()), None);
        assert_eq!(ClosedRep::Byte.encode(Value::integer(5).to_bits()), None);
        assert_eq!(ClosedRep::Static.encode(Value::integer(5).to_bits()), None);
    }

    #[test]
    fn maybe_byte_keeps_booleans_apart_from_absent_words() {
        assert_eq!(ClosedRep::MaybeByte.encode(Value::TRUE.to_bits()), Some(ClosedRep::true_word()));
        assert_eq!(ClosedRep::MaybeByte.encode(Value::FALSE.to_bits()), Some(Value::FALSE.to_bits()));
        assert_eq!(ClosedRep::MaybeByte.encode(Value::UNDEFINED.to_bits()), Some(ValueLayout::UNDEFINED_WORD as u64));
        assert_eq!(ClosedRep::MaybeByte.encode(Value::NULL.to_bits()), Some(ValueLayout::NULL_WORD as u64));
        assert_eq!(ClosedRep::MaybeByte.decode(ValueLayout::UNDEFINED_WORD as u64), Some(Value::UNDEFINED.to_bits()));
        assert_eq!(ClosedRep::MaybeByte.decode(ClosedRep::true_word()), Some(Value::TRUE.to_bits()));
        assert_eq!(ClosedRep::MaybeByte.encode(Value::integer(5).to_bits()), None);
        // A byte of 0 or 1 ORed into the false word is its boolean word.
        assert_eq!(ClosedRep::false_word() | 1, ClosedRep::true_word());
    }

    #[test]
    fn false_is_a_zero_byte_and_other_words_name_no_value() {
        assert_eq!(ClosedRep::Byte.encode(Value::FALSE.to_bits()), Some(0));
        assert_eq!(ClosedRep::Byte.decode(0), Some(Value::FALSE.to_bits()));
        assert_eq!(ClosedRep::Byte.decode(2), None);
        assert_eq!(Rep::Int32.decode(1 << 40), None);
        assert_eq!(ClosedRep::Word.decode(0x1000), None);
    }
}
