//! The string rows of `charCodeAt` and `charAt` over a flat string's units, and the unit forms
//! a comparison of a one-character string reads (`string_unit_at`), each at the string's width.

use super::*;
use crate::Value;

/// The largest ASCII code unit.
const ASCII_MAX: u64 = 0x7f;

/// The int32 payload of the value word `bits`, zero-extended: `None` (leaving at `miss`) unless
/// `bits` is an int32. A negative int32's payload is above every length, so an index test
/// against a length rejects it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int32_payload<S: Stage>(stage: &mut S, bits: S::Word, miss: S::Miss) -> Option<S::Word> {
    let is_int = super::super::value::is_kind(stage, bits, super::super::value::Kind::Int32);
    stage.guard(is_int, miss)?;
    Some(stage.and_imm(bits, u64::from(u32::MAX)))
}

/// The unit at `index` of the `units` run, which `index` is within.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unit_at<S: Stage>(stage: &mut S, width: UnitWidth, units: S::Word, index: S::Word) -> S::Word {
    super::super::code_units::code_unit(stage, width == UnitWidth::Wide, units, index)
}

/// `charCodeAt(index)` of the flat string of `length` units at `units`, `index` a value word:
/// the unit as an int32, or NaN outside the string. `None` (leaving at `miss`) for an index
/// that is no int32, which the native coerces.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn char_code_at<S: Stage>(
    stage: &mut S,
    width: UnitWidth,
    units: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let index = int32_payload(stage, index, miss)?;
    let inside = stage.ult(index, length);
    Some(stage.choose(
        inside,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let unit = unit_at(stage, width, units, index);
            super::super::value::int_word(stage, unit)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(Value::NAN.to_bits()),
    ))
}

/// `charAt(index)` of the flat string at `units` where the unit is ASCII: that unit, whose
/// one-character string the caller names (a shared string per unit). `None` (leaving at
/// `miss`) for an index that is no int32 or outside the string, or a unit past ASCII.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn char_at_ascii<S: Stage>(
    stage: &mut S,
    width: UnitWidth,
    units: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let index = int32_payload(stage, index, miss)?;
    let inside = stage.ult(index, length);
    stage.guard(inside, miss)?;
    char_at_unit(stage, width, units, index, miss)
}

/// The ASCII unit at `index` (inside the string) of the `units` run, leaving at `miss` for a unit
/// past ASCII in a wide string.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn char_at_unit<S: Stage>(
    stage: &mut S,
    width: UnitWidth,
    units: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let unit = unit_at(stage, width, units, index);
    // A narrow string's units are ASCII by its form.
    if width == UnitWidth::Wide {
        let past = stage.ugt_imm(unit, ASCII_MAX);
        let ascii = stage.not(past);
        stage.guard(ascii, miss)?;
    }
    Some(unit)
}

/// `charCodeAt` of `string`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn string_char_code_at<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    at_width(
        stage,
        string,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, width| char_code_at(stage, width, string.units, string.length, index, miss),
    )
}

/// `charAt` of `string`: the one-character string of the unit, from the
/// table of those strings at `table` (`Heap::ascii_unit_strings_base`, zero before the first
/// exists). `None` (leaving at `miss`) where the row leaves, or where the unit has no string
/// yet, which the native makes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn string_char_at<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    index: S::Word,
    table: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let present = stage.ne_imm(table, 0u32);
    stage.guard(present, miss)?;
    let unit = at_width(
        stage,
        string,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, width| char_at_ascii(stage, width, string.units, string.length, index, miss),
    )?;
    character_of_unit(stage, table, unit, miss)
}

/// The one-character string of the ASCII `unit` from the table at `table`, which the unit has once
/// it is made (`leaving at miss` where it has none yet).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn character_of_unit<S: Stage>(
    stage: &mut S,
    table: S::Word,
    unit: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let offset = stage.mul_imm(unit, size_of::<Value>() as u64);
    let address = stage.add(table, offset);
    let character = stage.load_u64(Region::HeapMeta.mutable(), address, 0);
    let made = stage.ne_imm(character, Value::UNDEFINED.to_bits());
    stage.guard(made, miss)?;
    Some(character)
}
