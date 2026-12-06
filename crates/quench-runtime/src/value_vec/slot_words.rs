//! The arena word of a slot: its encoding by slot type, decoding of staged reads, and narrow
//! words holding two narrow values each.

use super::*;

/// The word of an arena slot that holds `value`, where the slot's owner has type `owner`: the one
/// place a stored word is encoded. A slot of `Representation::Float64` holds its Number as the IEEE double (an
/// integer as the integral double; NaN is already canonical, so the word is a valid `Value` the
/// collector reads as a non-reference); any other slot holds the `Value` as it is.
#[inline(always)]
pub(crate) fn encode_slot(owner: SlotType, value: Value) -> Value {
    match owner.rep() {
        Representation::Float64 => value
            .as_int()
            .map_or(value, |int| Value::from_bits(f64::from(int).to_bits())),
        // Slots never hold Int64 words: `SlotType::rep` yields only Int32, Float64 or Tagged.
        Representation::Int64 => unreachable!("a slot word is never an Int64"),
        Representation::Int32 | Representation::Tagged => value,
    }
}

/// The `Value` that the arena word `word` holds, where the slot's owner has type `owner`: the one
/// place a stored word is decoded, `encode_slot`'s inverse. A double word is a Number as
/// `Value::number` makes it (an integral double in int32 range is an int32, `-0` stays a double);
/// a word that is no Number (the deleted marker a removed property leaves) is itself.
#[inline(always)]
pub(crate) fn decode_slot(owner: SlotType, word: Value) -> Value {
    match owner.rep() {
        // A tagged word (an int32, a reference, the deleted marker, a word a packed or narrow form
        // decoded) is canonical already: one tag test passes it. Only a raw double's bits take
        // `Value::number`'s canonical form.
        Representation::Float64 if word.is_tagged() => word,
        Representation::Float64 => Value::number(f64::from_bits(word.to_bits())),
        // Slots never hold Int64 words: `SlotType::rep` yields only Int32, Float64 or Tagged.
        Representation::Int64 => unreachable!("a slot word is never an Int64"),
        Representation::Int32 | Representation::Tagged => word,
    }
}

/// The `Value` of a word a staged read took from an arena run, whose owner the reader does not know
/// (`decode_slot` of `read_type`).
#[inline(always)]
pub fn decode_staged_word(word: u64) -> Value {
    decode_slot(read_type(), Value::from_bits(word))
}

/// `decode_staged_word` of a read whose row runs only where slots hold raw doubles (an own read
/// of a form not tagged, `dispatch_fast::own_formed_handler`): the Number decoding, which passes
/// any tagged word too, without testing the switch again.
#[inline(always)]
pub fn decode_float_word(word: u64) -> Value {
    decode_slot(SlotType::Number, Value::from_bits(word))
}

/// The type a word of a slot is decoded as where its owner is unknown to the reader (`decode_slot`):
/// Number where slots of that type hold raw doubles (`switches::float_slots`), whose decoding is the
/// identity on every canonical `Value`, so it reads the word of any owner; else the type of tagged words.
#[inline(always)]
pub(super) fn read_type() -> SlotType {
    if switches::float_slots() {
        SlotType::Number
    } else {
        SlotType::Tagged
    }
}

/// Narrow values packed into each word of a narrow run.
pub(super) const NARROW_VALUES_PER_WORD: usize = 2;

/// The words a narrow run of `len` values fills.
#[inline(always)]
pub(super) const fn narrow_words(len: usize) -> usize {
    len.div_ceil(NARROW_VALUES_PER_WORD)
}
/// The narrow value at `slot` of the narrow run whose first word is `words`.
///
/// # Safety
/// `words` addresses a narrow run holding `slot`.
#[inline(always)]
pub(super) unsafe fn narrow_slot(words: *const Value, slot: usize) -> u32 {
    let half = if cfg!(target_endian = "little") {
        slot % NARROW_VALUES_PER_WORD
    } else {
        NARROW_VALUES_PER_WORD - 1 - slot % NARROW_VALUES_PER_WORD
    };
    // SAFETY: the caller's run holds the word; a `Value` is a `u64`, two `u32` halves.
    unsafe {
        words
            .add(slot / NARROW_VALUES_PER_WORD)
            .cast::<u32>()
            .add(half)
            .read()
    }
}
