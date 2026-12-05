//! The string rows of `charCodeAt` and `charAt` over a flat string's units, and the unit forms
//! a comparison of a one-character string reads (`string_unit_at`), each at the string's width.

use super::*;
use super::super::builtins::{
    char_at_ascii, char_at_ascii_within, char_code_at, char_code_at_within,
};
use crate::Value;


/// `builtins::char_code_at` of `string`.
#[inline(always)]
pub fn string_char_code_at<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    at_width(
        stage,
        string,
        #[inline(always)]
        |stage, width| char_code_at(stage, width, string.units, string.length, index, miss),
    )
}

/// `string_char_code_at` of `string` for an index the caller proves below its length: the row with no
/// bounds test (`builtins::char_code_at_within`).
#[inline(always)]
pub fn string_char_code_at_within<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    at_width(
        stage,
        string,
        #[inline(always)]
        |stage, width| char_code_at_within(stage, width, string.units, index, miss),
    )
}

/// `string_char_at` for an index the caller proves below the string's length (`builtins::char_at_ascii_within`).
#[inline(always)]
pub fn string_char_at_within<S: Stage>(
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
        #[inline(always)]
        |stage, width| char_at_ascii_within(stage, width, string.units, index, miss),
    )?;
    character_of_unit(stage, table, unit, miss)
}

/// `builtins::char_at_ascii` of `string`: the one-character string of the unit, from the
/// table of those strings at `table` (`Heap::ascii_unit_strings_base`, zero before the first
/// exists). `None` (leaving at `miss`) where the row leaves, or where the unit has no string
/// yet, which the native makes.
#[inline(always)]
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
        #[inline(always)]
        |stage, width| char_at_ascii(stage, width, string.units, string.length, index, miss),
    )?;
    character_of_unit(stage, table, unit, miss)
}

/// The unit `string_char_at` names, before the table maps it to its one-character string: the
/// `char_at_ascii` row of `string`, leaving at `miss` where that row leaves. A comparison of the
/// one-character string with a one-unit constant decides on the unit alone, so the string is
/// never made (`Lowering::unit_compare`).
#[inline(always)]
pub fn string_unit_at<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    at_width(stage, string, |stage, width| {
        char_at_ascii(stage, width, string.units, string.length, index, miss)
    })
}

/// `string_unit_at` for an index the caller proves below the string's length (`char_at_ascii_within`).
#[inline(always)]
pub fn string_unit_at_within<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    at_width(stage, string, |stage, width| {
        char_at_ascii_within(stage, width, string.units, index, miss)
    })
}

/// The one-character string of the ASCII `unit` from the table at `table`, which the unit has once
/// it is made (`leaving at miss` where it has none yet).
#[inline(always)]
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
