//! The interpreter's reads of a flat string on `Concrete`: the string natives a concrete caller runs
//! (`concrete_char_code_at`, `concrete_char_at`), and the relative-index and code point helpers
//! the runtime's builtins share on the same stage.

use super::super::Concrete;
use super::super::concrete_projection::concrete_projection;
use super::super::spans::concrete_span;
use super::*;
use crate::Value;
use crate::staged::concrete::Arenas;
use crate::vm::wtf16::Units;

/// The shift of a pair's high unit in the packed word `push_code_point_units` reads.
const HIGH_UNIT_SHIFT: u64 = 16;

/// A flat string a concrete caller holds, in either form: its record among the string records
/// the stage resolves, read in place, or its units already viewed, which covers the forms a record
/// read leaves.
#[derive(Clone, Copy)]
pub enum ConcreteString<'a> {
    /// The string `value` among the string records the stage's arenas hold.
    Record {
        stage: Concrete<Arenas>,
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
            Self::Record { mut stage, value } => flat_string(&mut stage, value.to_bits(), ()),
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

concrete_projection!(
    /// The interpreter's `string_char_code_at` of `string` at `index`; `None` where the row leaves,
    /// which the caller answers through the native.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn concrete_char_code_at(string: ConcreteString<'_>, index: Value) -> Option<Value> => char_code_at_of, direct
);

#[cfg(not(stencil_build))]
#[inline(always)]
fn char_code_at_of(string: ConcreteString<'_>, index: Value) -> Option<Value> {
    let string = string.flat()?;
    let mut stage = Concrete::new();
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

concrete_projection!(
    /// The interpreter's `string_char_at` of `string` at `index`, from the table of one-unit strings
    /// at `table`; `None` where the row leaves.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn concrete_char_at(
        string: ConcreteString<'_>,
        table: *const Value,
        index: Value,
    ) -> Option<Value> => char_at_of, direct
);

#[cfg(not(stencil_build))]
#[inline(always)]
fn char_at_of(string: ConcreteString<'_>, table: *const Value, index: Value) -> Option<Value> {
    let string = string.flat()?;
    let mut stage = Concrete::new();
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

/// `relative_index_row` on `Concrete`: the position `index` names in a run of `length`, or `None`.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) fn relative_index(index: i64, length: usize, from_end: bool) -> Option<usize> {
    let mut stage = Concrete::new();
    let (inside, position) = relative_index_row(&mut stage, index as u64, length as u64, from_end);
    inside.then_some(position as usize)
}

/// The unit index that `String.prototype.at` (`from_end`) or `codePointAt` reads for the relative
/// `index` of `units` (`relative_index_row`); `None` where it lies outside.
#[cfg(not(stencil_build))]
#[inline]
pub(crate) fn relative_unit(units: Units<'_>, index: i64, from_end: bool) -> Option<usize> {
    relative_index(index, units.len(), from_end)
}

/// `code_point_units_row` on `Concrete`: `point`'s units pushed to `units`.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) fn push_code_point_units(units: &mut Vec<u16>, point: u32) {
    let mut stage = Concrete::new();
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
    let span = concrete_span(units);
    let mut stage = Concrete::new();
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
