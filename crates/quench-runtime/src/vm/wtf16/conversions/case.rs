//! The default (locale-free) full case mapping of `String.prototype.toUpperCase` and
//! `toLowerCase`, written straight into the result's units.

use super::super::{FlatUnits, JsString, Units};
use crate::staged::string_text;
use std::borrow::Cow;
use std::rc::Rc;

/// The one letter whose default lowercase depends on its context (SpecialCasing's
/// Final_Sigma): its strings take the run-wise host mapping (`vm::string::map_case`).
const CAPITAL_SIGMA: u16 = 0x03A3;

/// A code unit that case mapping reads and writes: a Latin-1 byte or a UTF-16 unit.
trait CaseUnit: Copy {
    /// The unit's value as UTF-16.
    fn wide(self) -> u16;

    /// The unit of value `unit`, if this width holds it.
    fn from_wide(unit: u16) -> Option<Self>;

    /// `units` as a run of this width.
    fn run(units: &[Self]) -> Units<'_>;
}

impl CaseUnit for u8 {
    fn wide(self) -> u16 {
        u16::from(self)
    }

    fn from_wide(unit: u16) -> Option<Self> {
        u8::try_from(unit).ok()
    }

    fn run(units: &[Self]) -> Units<'_> {
        Units::Latin1(units)
    }
}

impl CaseUnit for u16 {
    fn wide(self) -> u16 {
        self
    }

    fn from_wide(unit: u16) -> Option<Self> {
        Some(unit)
    }

    fn run(units: &[Self]) -> Units<'_> {
        Units::Wide(units)
    }
}

impl JsString {
    /// This string's full case mapping, `upper` or lower: the string itself where no unit
    /// changes, as primitive strings have no identity; `None` where a capital sigma's
    /// lowercase needs its context.
    pub(crate) fn default_case(&self, upper: bool) -> Option<Cow<'_, JsString>> {
        let mapped = match self.units() {
            Units::Ascii(bytes) => ascii_case(bytes, upper),
            Units::Latin1(bytes) => units_case(bytes, upper)?,
            Units::Wide(units) => units_case(units, upper)?,
        };
        Some(mapped.map_or(Cow::Borrowed(self), Cow::Owned))
    }
}

/// ASCII maps to ASCII unit for unit, straight into the result's storage; `None` where
/// nothing changes.
fn ascii_case(bytes: &[u8], upper: bool) -> Option<JsString> {
    let from = string_text::ascii_case_first_change(bytes, upper);
    if from == bytes.len() {
        return None;
    }
    Some(JsString::from_flat(FlatUnits::ascii_with(
        bytes.len(),
        |output| {
            // The case map writes every byte of the output (`string_text::ascii_case_from_raw`).
            string_text::ascii_case_from_raw(bytes, from, upper, output.as_mut_ptr().cast());
        },
    )))
}

/// The full mapping of `units` in their own width: a Latin-1 mapping that is not one Latin-1
/// character per unit (U+00B5, U+00DF and U+00FF uppercased) takes the UTF-16 mapping of the
/// whole text instead. `Some(None)` where nothing changes, `None` where a capital sigma lowers.
fn units_case<U: CaseUnit>(units: &[U], upper: bool) -> Option<Option<JsString>> {
    let Some(first) = units
        .iter()
        .position(|unit| !maps_to_itself(unit.wide(), upper))
    else {
        return Some(None);
    };
    if !upper
        && units[first..]
            .iter()
            .any(|unit| unit.wide() == CAPITAL_SIGMA)
    {
        return None;
    }
    let mut output = Vec::with_capacity(units.len());
    output.extend_from_slice(&units[..first]);
    if push_mapped(units, first, upper, &mut output).is_none() {
        let wide: Vec<u16> = units.iter().map(|unit| unit.wide()).collect();
        return units_case(wide.as_slice(), upper);
    }
    Some(Some(JsString::from_unit_run(U::run(&output))))
}

/// Pushes the full mapping of `units[from..]` onto `output`, in order; `None` where a mapped
/// unit is one `U` does not hold.
fn push_mapped<U: CaseUnit>(
    units: &[U],
    from: usize,
    upper: bool,
    output: &mut Vec<U>,
) -> Option<()> {
    let mut index = from;
    while let Some(&unit) = units.get(index) {
        index += 1;
        if let Some(byte) = ascii_unit(unit.wide()) {
            push_unit(output, u16::from(string_text::ascii_case_byte(byte, upper)))?;
            continue;
        }
        let pair = units
            .get(index)
            .and_then(|low| crate::unicode::decode_surrogate_pair(unit.wide(), low.wide()));
        index += usize::from(pair.is_some());
        match char::from_u32(pair.unwrap_or_else(|| u32::from(unit.wide()))) {
            Some(character) => push_case(output, character, upper)?,
            // A lone surrogate is not cased and maps to itself.
            None => output.push(unit),
        }
    }
    Some(())
}

fn push_unit<U: CaseUnit>(output: &mut Vec<U>, unit: u16) -> Option<()> {
    output.push(U::from_wide(unit)?);
    Some(())
}

fn ascii_unit(unit: u16) -> Option<u8> {
    u8::try_from(unit).ok().filter(u8::is_ascii)
}

/// Whether `unit` is a whole character whose mapping is itself.
fn maps_to_itself(unit: u16, upper: bool) -> bool {
    if let Some(byte) = ascii_unit(unit) {
        return string_text::ascii_case_byte(byte, upper) == byte;
    }
    let Some(character) = char::from_u32(u32::from(unit)) else {
        return false;
    };
    if upper {
        is_only(character, character.to_uppercase())
    } else {
        is_only(character, character.to_lowercase())
    }
}

fn is_only(character: char, mut mapped: impl ExactSizeIterator<Item = char>) -> bool {
    mapped.len() == 1 && mapped.next() == Some(character)
}

/// The most UTF-16 units one character takes: a surrogate pair.
const CHARACTER_MAX_UNITS: usize = 2;

/// `character`'s full mapping onto `output`, in `U`'s units; `None` where a mapped unit is one
/// `U` does not hold.
fn push_case<U: CaseUnit>(output: &mut Vec<U>, character: char, upper: bool) -> Option<()> {
    let mut buffer = [0; CHARACTER_MAX_UNITS];
    let mut fits = Some(());
    let mut push = |mapped: char| {
        for unit in mapped.encode_utf16(&mut buffer) {
            if push_unit(output, *unit).is_none() {
                fits = None;
            }
        }
    };
    if upper {
        character.to_uppercase().for_each(&mut push)
    } else {
        character.to_lowercase().for_each(&mut push)
    }
    fits
}

#[cfg(test)]
mod tests;
