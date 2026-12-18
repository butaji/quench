//! A string's record supplies the length of flat text and ropes. A reader of the
//! units also needs a flat run (`flat_record`). Parts have no count until they are
//! written out, and small strings live outside the record table.

use super::Stage;
use super::region::Region;
use super::stage::{Family, family_base, id_of_bits, id_of_index};
use super::string_layout::{
    KIND_PARTS, KIND_PIECES, KIND_ROPE, KIND_WIDE, STRING_KIND_OFFSET, STRING_LATIN1_UNIT_BYTES, STRING_LEN_OFFSET,
    STRING_RECORD_SIZE, STRING_RUN_OFFSET, STRING_WIDE_UNIT_BYTES,
};
use super::value::{Kind, is_kind, length_value};
use super::{ArenaStage, Table};
#[cfg(not(stencil_build))]
mod concrete;
#[cfg(not(stencil_build))]
pub(crate) use concrete::{concrete_length_of, concrete_string_length};

/// The truth `flat_truth` reports where no count is available: the caller decides.
const FLAT_TRUTH_UNDECIDED: u64 = 2;

/// The string arena's records: a direct string's record id names one by its index.
#[derive(Clone, Copy)]
pub(crate) struct StringRecords;

impl Family for StringRecords {
    const TABLE: Table = Table::StringRecords;
    const STRIDE: u64 = STRING_RECORD_SIZE as u64;
}

/// The Latin-1 unit arena's runs: a flat text's run is its index, one byte a unit.
#[derive(Clone, Copy)]
pub(crate) struct LatinUnits;

impl Family for LatinUnits {
    const TABLE: Table = Table::LatinUnits;
    const STRIDE: u64 = STRING_LATIN1_UNIT_BYTES;
}

/// The wide unit arena's runs: a flat text's run is its index, two bytes a unit.
#[derive(Clone, Copy)]
pub(crate) struct WideUnits;

impl Family for WideUnits {
    const TABLE: Table = Table::WideUnits;
    const STRIDE: u64 = STRING_WIDE_UNIT_BYTES;
}

/// The record of the direct string `value` and its kind word, where `value` is a direct string
/// that names a record (not a small string); `None` (leaving at `miss`) otherwise.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn string_record<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let is_string = is_kind(stage, value, Kind::DirectString);
    stage.guard(is_string, miss)?;
    // The small-id mask lies in the low word, so it reads `value` as it is.
    let small_bits = stage.and_imm(value, u64::from(crate::heap::SMALL_STRING_ID_MASK));
    let has_record = stage.ne_imm(small_bits, u64::from(crate::heap::SMALL_STRING_ID_BASE));
    stage.guard(has_record, miss)?;
    let record = id_of_bits::<S, StringRecords>(stage, value).resolve(stage);
    let kind = stage.load_u8(Region::HeapMeta.mutable(), record, STRING_KIND_OFFSET);
    Some((record, kind))
}

/// The record of the flat string `value` names, and whether its text is wide: `None` (leaving at
/// `miss`) for any other value, for a small string, or for a record that is not flat (a rope, a
/// string of parts or of pieces, which a row does not read).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn flat_record<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Cond)> {
    let (record, kind) = string_record(stage, value, miss)?;
    let rope = stage.eq_imm(kind, u64::from(KIND_ROPE));
    let parts = stage.eq_imm(kind, u64::from(KIND_PARTS));
    let pieces = stage.eq_imm(kind, u64::from(KIND_PIECES));
    let held = stage.any(rope, parts);
    let unflat = stage.any(held, pieces);
    let flat = stage.not(unflat);
    stage.guard(flat, miss)?;
    let wide = stage.eq_imm(kind, u64::from(KIND_WIDE));
    Some((record, wide))
}

/// The first unit and the unit count of the flat text whose record is `record`, the text being
/// wide where `wide` says: the run's address in its arena (`LatinUnits` or `WideUnits`), and the
/// record's length.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn unit_words<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    wide: S::Cond,
) -> (S::Word, S::Word) {
    let run = stage.load_u32(Region::HeapMeta.mutable(), record, STRING_RUN_OFFSET);
    let narrow_at = id_of_index::<_, LatinUnits>(run).resolve(stage);
    let wide_at = id_of_index::<_, WideUnits>(run).resolve(stage);
    let units = stage.select(wide, wide_at, narrow_at);
    (units, unit_count(stage, record))
}

/// The count carried by a flat or rope record.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn unit_count<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    stage.load_u32(Region::HeapMeta.mutable(), record, STRING_LEN_OFFSET)
}

/// Parts have a placeholder length. A rope already holds the sum of its halves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn record_length<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (record, kind) = string_record(stage, value, miss)?;
    let known = stage.ne_imm(kind, u64::from(KIND_PARTS));
    stage.guard(known, miss)?;
    Some(unit_count(stage, record))
}

/// The record's unit count as a tagged integer, leaving for counts past int32.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn string_length<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let length = record_length(stage, value, miss)?;
    length_value(stage, length, miss)
}

/// ToBoolean of a string from its count, or 2 if the record cannot decide.
/// Read only after proving the record exists.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn flat_truth<S: ArenaStage>(stage: &mut S, value: S::Word) -> S::Word {
    let is_string = is_kind(stage, value, Kind::DirectString);
    let present = family_base::<S, StringRecords>(stage);
    let present = stage.ne_imm(present, 0u32);
    let index = stage.and_imm(value, u64::from(u32::MAX));
    let small_bits = stage.and_imm(index, u64::from(crate::heap::SMALL_STRING_ID_MASK));
    let has_record = stage.ne_imm(small_bits, u64::from(crate::heap::SMALL_STRING_ID_BASE));
    let string = stage.all(is_string, present);
    let candidate = stage.all(string, has_record);
    stage.choose(
        candidate,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let record = id_of_index::<_, StringRecords>(index).resolve(stage);
            let kind = stage.load_u8(Region::HeapMeta.mutable(), record, STRING_KIND_OFFSET);
            let parts = stage.eq_imm(kind, u64::from(KIND_PARTS));
            stage.choose(
                parts,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| stage.constant(FLAT_TRUTH_UNDECIDED),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| nonempty_length(stage, record),
            )
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(FLAT_TRUTH_UNDECIDED),
    )
}

/// The truth word of a counted record is 1 when its length is nonzero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn nonempty_length<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    let length = unit_count(stage, record);
    let nonempty = stage.ne_imm(length, 0u32);
    let (one, zero) = (stage.constant(1), stage.constant(0));
    stage.select(nonempty, one, zero)
}

/// The `length` of `value`, a direct array (among the array records) or a direct
/// string (among the string records): `None` (leaving at `miss`) for any other value
/// or a form neither row reads.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn length_of<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let array = super::value::is_kind(stage, value, super::value::Kind::DirectArray);
    stage.choose_leaving(
        array,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| super::elements::array_length(stage, value, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| string_length(stage, value, miss),
    )
}

#[cfg(test)]
mod tests;
