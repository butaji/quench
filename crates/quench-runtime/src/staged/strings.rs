//! A flat string's units as a staged read of its record, and the string rows of `builtins`
//! over them where the width is the string's own: `charCodeAt`, `charAt` and `length` of a
//! string in a specializer's code. The record's form is read in place
//! (`vm::wtf16::native_string`): the two ASCII forms and the UTF-16 one; a rope, a slice, an
//! append-buffer prefix and a parts string are other tags, and leave at the row's `miss`.
//! The interpreter reads the same units through `FlatUnits::view`: `concrete_char_code_at` and
//! `concrete_char_at` take the string in either form (`ConcreteString`).

use super::Stage;
use super::builtins::{
    UnitWidth, char_at_ascii, char_at_ascii_within, char_code_at, char_code_at_within,
};
use super::region::Region;
use crate::Value;
use crate::vm::wtf16::JsString;
#[cfg(not(stencil_build))]
use crate::vm::wtf16::Units;
use crate::vm::wtf16::native_string as form;

#[path = "strings_trim.rs"]
mod trim;
pub use trim::{is_trim_space, trim_bounds};

#[path = "strings_fill.rs"]
mod fill;
pub use fill::{pad_into_row, repeat_into_row};

/// The first unit of each surrogate half (`0xD800..=0xDBFF`, `0xDC00..=0xDFFF`), and the units
/// in each half and in both together.
const HIGH_SURROGATES_START: u64 = 0xD800;
const LOW_SURROGATES_START: u64 = 0xDC00;
const SURROGATE_HALF_UNITS: u64 = 0x400;
const SURROGATE_RANGE_UNITS: u64 = 0x800;
/// A surrogate pair's payload: ten bits of its code point, masked and shifted out of the pair.
const SURROGATE_PAYLOAD_BITS: u64 = 10;
const SURROGATE_PAYLOAD_MASK: u64 = 0x3FF;
/// The first code point past the BMP, which a pair's payload is offset by.
const SUPPLEMENTARY_BASE: u64 = 0x10000;
/// The unit a lone surrogate becomes (`toWellFormed`).
const REPLACEMENT_UNIT: u64 = 0xFFFD;
/// The bytes of a wide unit (a narrow unit is one byte).
const WIDE_UNIT_BYTES: u64 = 2;
/// The shift of a pair's high unit in the packed word `push_code_point_units` reads.
const HIGH_UNIT_SHIFT: u64 = 16;
/// The top bit of a word: a relative index's sign (`relative_index_row`), and the mark a lone
/// surrogate's index carries (`lone_surrogate_row`).
const TOP_BIT: u64 = 63;
const LONE_MARK: u64 = 1 << TOP_BIT;

/// A flat string's units as the words a row reads: the address of the first, how many there
/// are, and whether each is two bytes (one) or one (zero).
#[derive(Clone, Copy)]
pub struct FlatString<W> {
    pub units: W,
    pub length: W,
    pub wide: W,
}

/// The flat string `value` names among the string records at `record_base`: its units, length
/// and width, read from its record (`string_length::unit_record`: a flat form or an ASCII prefix),
/// or `None` (leaving at `miss`) where that leaves.
#[inline(always)]
pub fn flat_string<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<FlatString<S::Word>> {
    let (record, short, wide, prefix) =
        super::string_length::unit_record(stage, record_base, value, miss)?;
    let (units, length) = super::string_length::unit_words(stage, record, short, prefix);
    let (one, zero) = (stage.constant(1), stage.constant(0));
    let wide = stage.select(wide, one, zero);
    Some(FlatString {
        units,
        length,
        wide,
    })
}

/// The units of the flat string whose record is `record`, in the form `short` names: the record's
/// own, else its shared buffer's. Every form keeps the words of both layouts inside the record, so
/// each is read and the form selects. A record's suballocations may change when the VM runs, so a
/// row reads them where it uses them, not held across a safepoint.
#[inline(always)]
pub fn record_units<S: Stage>(stage: &mut S, record: S::Word, short: S::Cond) -> S::Word {
    let pointer = stage.load_u64(
        Region::HeapMeta.mutable(),
        record,
        form::SHARED_POINTER_OFFSET,
    );
    let shared_units = stage.add_imm(pointer, form::shared_units_offset());
    let short_units = stage.add_imm(record, form::SHORT_UNITS_OFFSET);
    stage.select(short, short_units, shared_units)
}

/// The length of the flat string whose record is `record`, in the form `short` names. A string's
/// length never changes, so a loop may hold it (`loop_strings`).
#[inline(always)]
pub fn record_length<S: Stage>(stage: &mut S, record: S::Word, short: S::Cond) -> S::Word {
    let shared_length = stage.load_u64(
        Region::HeapMeta.mutable(),
        record,
        form::SHARED_LENGTH_OFFSET,
    );
    let short_length = stage.load_u8(
        Region::HeapMeta.mutable(),
        record,
        form::SHORT_LENGTH_OFFSET,
    );
    stage.select(short, short_length, shared_length)
}

/// `row` of `string` at its own width.
#[inline(always)]
fn at_width<S: Stage>(
    stage: &mut S,
    string: FlatString<S::Word>,
    row: impl Fn(&mut S, UnitWidth) -> Option<S::Word>,
) -> Option<S::Word> {
    let wide = stage.ne_imm(string.wide, 0u32);
    stage.choose_leaving(
        wide,
        #[inline(always)]
        |stage| row(stage, UnitWidth::Wide),
        #[inline(always)]
        |stage| row(stage, UnitWidth::Narrow),
    )
}

/// A string native over a flat string: `charCodeAt`, and `charAt` from the table of one-unit
/// strings. The interpreter (`concrete_char_code_at`, `concrete_char_at`) and the b-jit's builtin
/// rows run it through the one step, `step_string_native_of`.
#[derive(Clone, Copy)]
pub enum StringNative<W> {
    /// `charCodeAt` of `string` at the index value word `index`.
    CharCodeAt { string: FlatString<W>, index: W },
    /// `charAt` of `string` at `index`, from the one-unit strings at `table`.
    CharAt {
        string: FlatString<W>,
        index: W,
        table: W,
    },
}

/// The value word `native` answers: the one step of a string native, on any stage. `None`
/// (leaving at `miss`) where its row leaves (`string_char_code_at`, `string_char_at`).
#[inline(always)]
pub fn step_string_native_of<S: Stage>(
    stage: &mut S,
    native: StringNative<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    match native {
        StringNative::CharCodeAt { string, index } => {
            string_char_code_at(stage, string, index, miss)
        }
        StringNative::CharAt {
            string,
            index,
            table,
        } => string_char_at(stage, string, index, table, miss),
    }
}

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

#[cfg(not(stencil_build))]
/// A flat string a concrete caller holds, in either form: its record among the string records
/// at `records`, read in place, or its units already viewed, which covers the forms a record
/// read leaves.
#[derive(Clone, Copy)]
pub enum ConcreteString<'a> {
    /// The string `value` among the string records at `records`.
    Record {
        records: *const JsString,
        value: Value,
    },
    /// The units of a flat string.
    Units(Units<'a>),
}

#[cfg(not(stencil_build))]
impl ConcreteString<'_> {
    /// This string's units as the words a row reads, or `None` where a record read leaves.
    #[inline(always)]
    fn flat(self) -> Option<FlatString<u64>> {
        match self {
            Self::Record { records, value } => {
                let mut stage = super::Concrete::new(std::ptr::null());
                flat_string(&mut stage, records as u64, value.to_bits(), ())
            }
            Self::Units(units) => {
                let wide = u64::from(matches!(units, Units::Wide(_)));
                let (base, length) = match units {
                    Units::Ascii(bytes) => (bytes.as_ptr() as u64, bytes.len() as u64),
                    Units::Wide(units) => (units.as_ptr() as u64, units.len() as u64),
                    // Latin-1 is no native row's form: the row leaves at its miss.
                    Units::Latin1(_) => return None,
                };
                Some(FlatString {
                    units: base,
                    length,
                    wide,
                })
            }
        }
    }
}

#[cfg(not(stencil_build))]
/// The interpreter's `string_char_code_at` of `string` at `index`; `None` where the row leaves,
/// which the caller answers through the native.
#[inline(always)]
pub fn concrete_char_code_at(string: ConcreteString<'_>, index: Value) -> Option<Value> {
    let string = string.flat()?;
    let mut stage = super::Concrete::new(std::ptr::null());
    step_string_native_of(
        &mut stage,
        StringNative::CharCodeAt {
            string,
            index: index.to_bits(),
        },
        (),
    )
    .map(Value::from_bits)
}

#[cfg(not(stencil_build))]
/// The interpreter's `string_char_at` of `string` at `index`, from the table of one-unit strings
/// at `table`; `None` where the row leaves.
#[inline(always)]
pub fn concrete_char_at(
    string: ConcreteString<'_>,
    table: *const Value,
    index: Value,
) -> Option<Value> {
    let string = string.flat()?;
    let mut stage = super::Concrete::new(std::ptr::null());
    step_string_native_of(
        &mut stage,
        StringNative::CharAt {
            string,
            index: index.to_bits(),
            table: table as u64,
        },
        (),
    )
    .map(Value::from_bits)
}

/// The position a relative `index` (an integer word) names in a run of `length` elements or
/// units, and whether it lies inside: a negative index counts back from the end where `from_end`
/// (`at`), and is outside otherwise (`codePointAt`). The one body of `String.prototype.at`,
/// `codePointAt`, `Array.prototype.at` and `with` for every tier.
#[inline(always)]
pub fn relative_index_row<S: Stage>(
    stage: &mut S,
    index: S::Word,
    length: S::Word,
    from_end: bool,
) -> (S::Cond, S::Word) {
    let position = if from_end {
        let sign = stage.shr_imm(index, TOP_BIT);
        let below = stage.ne_imm(sign, 0u64);
        let counted = stage.add(length, index);
        stage.select(below, counted, index)
    } else {
        index
    };
    // A position below zero is a huge unsigned word, past any length.
    (stage.ult(position, length), position)
}

/// `relative_index_row` on `Concrete`: the position `index` names in a run of `length`, or `None`.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) fn relative_index(index: i64, length: usize, from_end: bool) -> Option<usize> {
    let mut stage = super::Concrete::new(std::ptr::null());
    let (inside, position) = relative_index_row(&mut stage, index as u64, length as u64, from_end);
    inside.then_some(position as usize)
}

/// The unit index that `String.prototype.at` (`from_end`) or `codePointAt` reads for the relative
/// `index` of `units` (`relative_index_row`); `None` where it lies outside.
#[cfg(not(stencil_build))]
pub(crate) fn relative_unit(units: Units<'_>, index: i64, from_end: bool) -> Option<usize> {
    relative_index(index, units.len(), from_end)
}

/// The code point that `codePointAt` answers at the unit `index` (inside the `length` units at
/// `units`, two bytes a unit where `wide`): the supplementary code point of a high surrogate
/// followed by a low one, else the unit itself. The one body for every tier.
#[inline(always)]
pub fn code_point_at_row<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    length: S::Word,
    index: S::Word,
) -> S::Word {
    let first = super::code_units::code_unit(stage, wide, units, index);
    if !wide {
        return first;
    }
    let from_high = stage.add_imm(first, HIGH_SURROGATES_START.wrapping_neg());
    let span = stage.constant(SURROGATE_HALF_UNITS);
    let high = stage.ult(from_high, span);
    let next = stage.add_imm(index, 1u64);
    let room = stage.ult(next, length);
    let pairable = stage.all(high, room);
    stage.choose(
        pairable,
        #[inline(always)]
        |stage| {
            let second = super::code_units::code_unit(stage, true, units, next);
            let from_low = stage.add_imm(second, LOW_SURROGATES_START.wrapping_neg());
            let span = stage.constant(SURROGATE_HALF_UNITS);
            let low = stage.ult(from_low, span);
            let upper = stage.mul_imm(from_high, SURROGATE_HALF_UNITS);
            let joined = stage.add(upper, from_low);
            let point = stage.add_imm(joined, SUPPLEMENTARY_BASE);
            stage.select(low, point, first)
        },
        #[inline(always)]
        |_| first,
    )
}

/// The UTF-16 units of the code point `point` (at most U+10FFFF): one unit, the point itself,
/// for a point up to U+FFFF (a lone surrogate too), else the two units of its surrogate pair,
/// the high one in the low 16 bits and the low one above it. Nonzero high bits mean two units,
/// since a low surrogate is never zero. The inverse of `code_point_at_row`.
#[inline(always)]
pub fn code_point_units_row<S: Stage>(stage: &mut S, point: S::Word) -> S::Word {
    let limit = stage.constant(SUPPLEMENTARY_BASE);
    let single = stage.ult(point, limit);
    stage.choose(
        single,
        #[inline(always)]
        |_| point,
        #[inline(always)]
        |stage| {
            let payload = stage.add_imm(point, SUPPLEMENTARY_BASE.wrapping_neg());
            let top = stage.shr_imm(payload, SURROGATE_PAYLOAD_BITS);
            let high = stage.add_imm(top, HIGH_SURROGATES_START);
            let bottom = stage.and_imm(payload, SURROGATE_PAYLOAD_MASK);
            let low = stage.add_imm(bottom, LOW_SURROGATES_START);
            let shifted = stage.mul_imm(low, SUPPLEMENTARY_BASE);
            stage.or(high, shifted)
        },
    )
}

/// `code_point_units_row` on `Concrete`: `point`'s units pushed to `units`.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) fn push_code_point_units(units: &mut Vec<u16>, point: u32) {
    let mut stage = super::Concrete::new(std::ptr::null());
    let packed = code_point_units_row(&mut stage, u64::from(point));
    units.push(packed as u16);
    if packed >> HIGH_UNIT_SHIFT != 0 {
        units.push((packed >> HIGH_UNIT_SHIFT) as u16);
    }
}

/// `code_point_at_row` on `Concrete` over `units`; `None` past the end.
#[cfg(not(stencil_build))]
pub(crate) fn code_point_at(units: Units<'_>, index: usize) -> Option<u32> {
    if index >= units.len() {
        return None;
    }
    let span = super::spans::concrete_span(units);
    let mut stage = super::Concrete::new(std::ptr::null());
    Some(code_point_at_row(
        &mut stage,
        span.form.wide(),
        span.units,
        span.length,
        index as u64,
    ) as u32)
}

/// The code unit `String.fromCharCode` stores for an argument whose ToNumber is `number`: its
/// ToUint16, the low sixteen bits of the number's integer part (`value::number_to_u32`).
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) fn from_char_code_unit(number: f64) -> u16 {
    crate::value::number_to_u32(number) as u16
}

/// One past the first surrogate unit at or after `from` (`from < length`) in the `length` wide
/// units at `units`, or `length` where there is none: the hot scan of `lone_surrogate_row`, which
/// tells the two apart by the unit before the answer.
#[inline(always)]
fn past_surrogate<S: Stage>(
    stage: &mut S,
    units: S::Word,
    length: S::Word,
    from: S::Word,
) -> S::Word {
    let [past] = stage.loop_words(
        [from],
        #[inline(always)]
        |stage, [index]| {
            let surrogate = surrogate_at(stage, units, index);
            let next = stage.add_imm(index, 1u64);
            let room = stage.ult(next, length);
            let plain = stage.not(surrogate);
            (stage.all(plain, room), [next])
        },
    );
    past
}

/// Whether the wide unit at `index` is a surrogate (0xD800..=0xDFFF).
#[inline(always)]
fn surrogate_at<S: Stage>(stage: &mut S, units: S::Word, index: S::Word) -> S::Cond {
    let unit = super::code_units::code_unit(stage, true, units, index);
    let from_high = stage.add_imm(unit, HIGH_SURROGATES_START.wrapping_neg());
    let span = stage.constant(SURROGATE_RANGE_UNITS);
    stage.ult(from_high, span)
}

/// The index of the first lone surrogate at or after `from` in the `length` wide units at
/// `units` (a high surrogate with no low one after it, or a low one with no high one before it),
/// or `length` where there is none. A pair is stepped over whole. The one body of
/// `isWellFormed` and `toWellFormed` for every tier; a narrow string holds no surrogate.
#[inline(always)]
pub fn lone_surrogate_row<S: Stage>(
    stage: &mut S,
    units: S::Word,
    length: S::Word,
    from: S::Word,
) -> S::Word {
    let some = stage.ult(from, length);
    stage.choose(
        some,
        #[inline(always)]
        |stage| {
            // Each turn scans to the next surrogate; a pair resumes after it, a lone one or the end
            // leaves with its index marked by the top bit.
            let [found] = stage.loop_words(
                [from],
                #[inline(always)]
                |stage, [start]| {
                    let past = past_surrogate(stage, units, length, start);
                    let index = stage.add_imm(past, u64::MAX);
                    let step = lone_surrogate_step(stage, units, length, past, index);
                    let mark = stage.shr_imm(step, TOP_BIT);
                    let lone = stage.ne_imm(mark, 0u64);
                    let room = stage.ult(step, length);
                    let clear = stage.not(lone);
                    (stage.all(clear, room), [step])
                },
            );
            let mark = stage.shr_imm(found, TOP_BIT);
            let lone = stage.ne_imm(mark, 0u64);
            let index = stage.and_imm(found, u64::MAX >> 1);
            stage.select(lone, index, length)
        },
        #[inline(always)]
        |_| length,
    )
}

/// The step `lone_surrogate_row` takes at the surrogate `index` (`past` is one past it): past the
/// pair when `index` is a high surrogate that `past` completes with a low one, else `index` marked
/// lone. Where the scan ends with no surrogate (`length`), it marks `length` lone.
fn lone_surrogate_step<S: Stage>(
    stage: &mut S,
    units: S::Word,
    length: S::Word,
    past: S::Word,
    index: S::Word,
) -> S::Word {
    let surrogate = surrogate_at(stage, units, index);
    stage.choose(
        surrogate,
        #[inline(always)]
        |stage| {
            let unit = super::code_units::code_unit(stage, true, units, index);
            let from_high = stage.add_imm(unit, HIGH_SURROGATES_START.wrapping_neg());
            let quarter = stage.constant(SURROGATE_HALF_UNITS);
            let high = stage.ult(from_high, quarter);
            let room = stage.ult(past, length);
            let pairable = stage.all(high, room);
            let paired = stage.choose(
                pairable,
                #[inline(always)]
                |stage| {
                    let low = super::code_units::code_unit(stage, true, units, past);
                    let from_low = stage.add_imm(low, LOW_SURROGATES_START.wrapping_neg());
                    let quarter = stage.constant(SURROGATE_HALF_UNITS);
                    let is_low = stage.ult(from_low, quarter);
                    let (one, none) = (stage.constant(1), stage.constant(0));
                    stage.select(is_low, one, none)
                },
                #[inline(always)]
                |stage| stage.constant(0),
            );
            let pair = stage.ne_imm(paired, 0u64);
            let after = stage.add_imm(past, 1u64);
            let lone = stage.or_imm(index, LONE_MARK);
            stage.select(pair, after, lone)
        },
        #[inline(always)]
        |stage| stage.or_imm(length, LONE_MARK),
    )
}

/// `toWellFormed` of the `length` wide units at `units` written to the `length` units at `out`:
/// each run up to a lone surrogate copied, the surrogate replaced by U+FFFD.
#[inline(always)]
pub fn to_well_formed_row<S: Stage>(stage: &mut S, units: S::Word, length: S::Word, out: S::Word) {
    let some = stage.ne_imm(length, 0u64);
    stage.choose(
        some,
        #[inline(always)]
        |stage| {
            let zero = stage.constant(0);
            let [_] = stage.loop_words(
                [zero],
                #[inline(always)]
                |stage, [from]| {
                    let lone = lone_surrogate_row(stage, units, length, from);
                    let count = stage.sub(lone, from);
                    let offset = stage.mul_imm(from, WIDE_UNIT_BYTES);
                    let (source, target) = (stage.add(units, offset), stage.add(out, offset));
                    stage.copy_span(true, target, source, count);
                    let inside = stage.ult(lone, length);
                    stage.choose(
                        inside,
                        #[inline(always)]
                        |stage| {
                            let offset = stage.mul_imm(lone, WIDE_UNIT_BYTES);
                            let at = stage.add(out, offset);
                            let replacement = stage.constant(REPLACEMENT_UNIT);
                            stage.store_u16(Region::HeapMeta.mutable(), at, 0, replacement);
                            stage.constant(0)
                        },
                        #[inline(always)]
                        |stage| stage.constant(0),
                    );
                    let next = stage.add_imm(lone, 1u64);
                    (stage.ult(next, length), [next])
                },
            );
            stage.constant(0)
        },
        #[inline(always)]
        |stage| stage.constant(0),
    );
}

#[cfg(test)]
#[path = "strings_tests.rs"]
mod tests;
