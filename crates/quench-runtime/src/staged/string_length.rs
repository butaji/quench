//! A string's record supplies the length of flat text and ropes. A reader of the
//! units also needs a flat run (`flat_record`). Parts have no count until they are
//! written out, and small strings live outside the record table.

use super::Stage;
use super::region::Region;
use super::string_layout::{
    KIND_PARTS, KIND_ROPE, KIND_WIDE, STRING_KIND_OFFSET, STRING_LEN_OFFSET, STRING_RECORD_SIZE,
    STRING_RUN_OFFSET, STRING_WIDE_UNIT_BYTES, StringBases,
};
use super::value::{Kind, is_kind, length_value};
use crate::staged::ArenaStage;
#[cfg(not(stencil_build))]
mod concrete;
#[cfg(not(stencil_build))]
pub(crate) use concrete::{concrete_length_of, concrete_string_length};

/// The truth `flat_truth` reports where no count is available: the caller decides.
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
    (units, unit_count(stage, record))
}

/// The count carried by a flat or rope record.
#[inline(always)]
pub(crate) fn unit_count<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    stage.load_u32(Region::HeapMeta.mutable(), record, STRING_LEN_OFFSET)
}

/// Parts have a placeholder length. A rope already holds the sum of its halves.
#[inline(always)]
fn record_length<S: Stage>(
    stage: &mut S,
    records: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (record, kind) = string_record(stage, records, value, miss)?;
    let known = stage.ne_imm(kind, u64::from(KIND_PARTS));
    stage.guard(known, miss)?;
    Some(unit_count(stage, record))
}

/// The record's unit count as a tagged integer, leaving for counts past int32.
#[inline(always)]
pub(crate) fn string_length<S: Stage>(
    stage: &mut S,
    bases: StringBases<S::Word>,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let length = record_length(stage, bases.records, value, miss)?;
    length_value(stage, length, miss)
}

/// ToBoolean of a string from its count, or 2 if the record cannot decide.
/// Read only after proving the record exists.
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
            let parts = stage.eq_imm(kind, u64::from(KIND_PARTS));
            stage.choose(
                parts,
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

/// The truth word of a counted record is 1 when its length is nonzero.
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
pub(crate) fn length_of<S: ArenaStage>(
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

#[cfg(test)]
mod tests;
