//! A flat string's record and its `length` as a staged read of it. The record is read in place
//! (`staged::string_layout`): its text's kind, length and run. A flat text's units are a run of
//! its arena, at the arena's base (`StringBases`) plus the run's id times the unit size. A rope
//! and a parts string are other kinds, and each row leaves at its `miss`; a small string has no
//! record (`Heap::small_string_text`). The interpreter reads the same word through
//! `concrete_string_length`, and the string rows the units (`strings::flat_string`).

use super::Stage;
use super::region::Region;
use super::string_layout::{
    KIND_PARTS, KIND_ROPE, KIND_WIDE, STRING_KIND_OFFSET, STRING_LEN_OFFSET, STRING_RECORD_SIZE,
    STRING_RUN_OFFSET, STRING_WIDE_UNIT_BYTES, StringBases,
};
use super::value::{Kind, is_kind, length_value};
use crate::Value;

/// The truth `flat_truth` reports where no flat record reads: the caller decides.
const FLAT_TRUTH_UNDECIDED: u64 = 2;

/// The record of the direct string `value` and its kind word, where `value` is a direct string
/// that names a record (not a small string); `None` (leaving at `miss`) otherwise.
#[inline(always)]
fn string_record<S: Stage>(
    stage: &mut S,
    records: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let is_string = is_kind(stage, value, Kind::DirectString);
    stage.guard(is_string, miss)?;
    // The small-id mask lies in the low word, so it reads `value` as it is.
    let small_bits = stage.and_imm(value, u64::from(crate::heap::SMALL_STRING_ID_MASK));
    let has_record = stage.ne_imm(small_bits, u64::from(crate::heap::SMALL_STRING_ID_BASE));
    stage.guard(has_record, miss)?;
    let index = stage.and_imm(value, u64::from(u32::MAX));
    let offset = stage.mul_imm(index, STRING_RECORD_SIZE as u64);
    let record = stage.add(records, offset);
    let kind = stage.load_u8(Region::HeapMeta.mutable(), record, STRING_KIND_OFFSET);
    Some((record, kind))
}

/// The record of the flat string `value` names among the string records in `bases`, and whether
/// its text is wide: `None` (leaving at `miss`) for any other value, for a small string, or for a
/// record that is not flat (a rope or a string of parts, which a row does not read).
#[inline(always)]
pub(crate) fn flat_record<S: Stage>(
    stage: &mut S,
    bases: StringBases<S::Word>,
    value: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Cond)> {
    let (record, kind) = string_record(stage, bases.records, value, miss)?;
    let rope = stage.eq_imm(kind, u64::from(KIND_ROPE));
    let parts = stage.eq_imm(kind, u64::from(KIND_PARTS));
    let unflat = stage.any(rope, parts);
    let flat = stage.not(unflat);
    stage.guard(flat, miss)?;
    let wide = stage.eq_imm(kind, u64::from(KIND_WIDE));
    Some((record, wide))
}

/// The first unit and the unit count of the flat text whose record is `record`, the text being
/// wide where `wide` says: the run's address in its arena (`bases`), and the record's length.
#[inline(always)]
pub(crate) fn unit_words<S: Stage>(
    stage: &mut S,
    bases: StringBases<S::Word>,
    record: S::Word,
    wide: S::Cond,
) -> (S::Word, S::Word) {
    let run = stage.load_u32(Region::HeapMeta.mutable(), record, STRING_RUN_OFFSET);
    let narrow_at = stage.add(bases.latin1, run);
    let wide_bytes = stage.mul_imm(run, STRING_WIDE_UNIT_BYTES);
    let wide_at = stage.add(bases.wide, wide_bytes);
    let units = stage.select(wide, wide_at, narrow_at);
    let length = stage.load_u32(Region::HeapMeta.mutable(), record, STRING_LEN_OFFSET);
    (units, length)
}

/// The unit count of the string whose record `flat_record` read.
#[inline(always)]
pub(crate) fn unit_count<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    stage.load_u32(Region::HeapMeta.mutable(), record, STRING_LEN_OFFSET)
}

/// The unit count of the flat string `value` names among the string records in `bases`
/// (`flat_record`), as an int32 word: `None` (leaving at `miss`) where `flat_record` leaves or
/// for a length past int32.
#[inline(always)]
pub(crate) fn string_length<S: Stage>(
    stage: &mut S,
    bases: StringBases<S::Word>,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (record, _) = flat_record(stage, bases, value, miss)?;
    let length = unit_count(stage, record);
    length_value(stage, length, miss)
}

/// ToBoolean of the string `value` among the string records in `bases`, read from its record
/// without leaving: 1 where the flat string's length is nonzero, 0 where it is empty, and 2 where
/// no flat record reads (a value that is no string, a small string, a rope or a parts string, or
/// no record base yet), which the caller decides. The record is read only on the path where
/// `flat_record` would continue, so nothing is loaded from an address it would not read.
#[inline(always)]
pub fn flat_truth<S: Stage>(stage: &mut S, bases: StringBases<S::Word>, value: S::Word) -> S::Word {
    let is_string = is_kind(stage, value, Kind::DirectString);
    let present = stage.ne_imm(bases.records, 0u32);
    let index = stage.and_imm(value, u64::from(u32::MAX));
    let small_bits = stage.and_imm(index, u64::from(crate::heap::SMALL_STRING_ID_MASK));
    let has_record = stage.ne_imm(small_bits, u64::from(crate::heap::SMALL_STRING_ID_BASE));
    let string = stage.all(is_string, present);
    let candidate = stage.all(string, has_record);
    stage.choose(
        candidate,
        #[inline(always)]
        |stage| {
            let offset = stage.mul_imm(index, STRING_RECORD_SIZE as u64);
            let record = stage.add(bases.records, offset);
            let kind = stage.load_u8(Region::HeapMeta.mutable(), record, STRING_KIND_OFFSET);
            let rope = stage.eq_imm(kind, u64::from(KIND_ROPE));
            let parts = stage.eq_imm(kind, u64::from(KIND_PARTS));
            let unflat = stage.any(rope, parts);
            stage.choose(
                unflat,
                #[inline(always)]
                |stage| stage.constant(FLAT_TRUTH_UNDECIDED),
                #[inline(always)]
                |stage| nonempty_length(stage, record),
            )
        },
        #[inline(always)]
        |stage| stage.constant(FLAT_TRUTH_UNDECIDED),
    )
}

/// The truth word of the flat record at `record`: 1 where its length is nonzero, else 0.
#[inline(always)]
fn nonempty_length<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    let length = unit_count(stage, record);
    let nonempty = stage.ne_imm(length, 0u32);
    let (one, zero) = (stage.constant(1), stage.constant(0));
    stage.select(nonempty, one, zero)
}

/// The `length` of `value`, a direct array (among the array records at `arrays`) or a direct
/// string (among the string records in `strings`): `None` (leaving at `miss`) for any other value
/// or a form neither row reads.
#[inline(always)]
pub(crate) fn length_of<S: Stage>(
    stage: &mut S,
    (arrays, strings): (S::Word, StringBases<S::Word>),
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let array = super::value::is_kind(stage, value, super::value::Kind::DirectArray);
    stage.choose_leaving(
        array,
        #[inline(always)]
        |stage| super::elements::array_length(stage, arrays, value, miss),
        #[inline(always)]
        |stage| string_length(stage, strings, value, miss),
    )
}

/// The interpreter's `string_length` of the string `value` among the records in `bases`:
/// `None` for a form the row does not read, which the caller reads through the string's units.
#[inline(always)]
pub(crate) fn concrete_string_length(bases: StringBases<u64>, value: Value) -> Option<Value> {
    let mut stage = super::Concrete::new(std::ptr::null());
    string_length(&mut stage, bases, value.to_bits(), ()).map(Value::from_bits)
}

/// The interpreter's `length_of` of `value`, among the array records at `arrays` and the string
/// records in `strings`.
#[inline(always)]
pub(crate) fn concrete_length_of(
    arrays: *const crate::heap::ArrayObject,
    strings: StringBases<u64>,
    value: Value,
) -> Option<Value> {
    let mut stage = super::Concrete::new(std::ptr::null());
    length_of(&mut stage, (arrays as u64, strings), value.to_bits(), ()).map(Value::from_bits)
}

#[cfg(test)]
mod tests;
