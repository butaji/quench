//! primitive method dispatch: string text units.

use super::*;

impl Vm {
    /// The receiver string, sharing its units rather than copying them.
    pub(super) fn string_receiver_text(
        &self,
        value: Value,
    ) -> Result<super::super::wtf16::JsString, JsError> {
        match self.heap.get(value) {
            _ if let Some(text) = self.heap.string(value) => Ok(text.clone()),
            _ => Err(JsError("string method receiver is not a string".into())),
        }
    }

    /// The string value of `text`'s units `range`, sharing long ASCII storage.
    pub(in crate::vm) fn string_substring(
        &mut self,
        text: &super::super::wtf16::JsString,
        range: std::ops::Range<usize>,
    ) -> Result<Value, JsError> {
        Ok(self.heap.alloc_string(text.substring(range)))
    }

    /// The general body of `indexOf`, `lastIndexOf`, `includes`, `startsWith` and `endsWith`: the
    /// receiver's text, the RegExp check of `includes`, `startsWith` and `endsWith`, the search's
    /// ToString and the position's ToNumber run in that order, each possibly running guest code.
    /// The search itself is `staged::string_search::search` from the clamped position, as the in-place
    /// body makes it.
    pub(super) fn string_search_general(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(receiver) = self.heap.string(this).cloned() else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        let search_value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let is_regexp_checked = matches!(
            native,
            Native::StringIncludes | Native::StringStartsWith | Native::StringEndsWith
        );
        if is_regexp_checked && self.regexp_is_regexp(p, search_value)? {
            return Err(self.type_error(p, "search string cannot be a RegExp".into()));
        }
        let search = self.coerce_js_string(p, search_value)?;
        let length = receiver.units().len();
        let number = match args.get(1).copied() {
            Some(value) if !value.is_undefined() => self.to_number(p, value)?,
            _ => crate::staged::string_search::search_default(native, length),
        };
        let position = crate::staged::string_search::clamped_position(native, number, length);
        Ok(crate::staged::string_search::search(
            native,
            receiver.units(),
            search.units(),
            position,
        ))
    }

    /// `String.fromCharCode` of Numbers, whose ToNumber runs no guest code; `None` when any
    /// argument is another value.
    pub fn from_char_code_numbers(&mut self, args: &[Value]) -> Option<Value> {
        // One code unit, as `fromCharCode(byte)` in a decode loop: its string with no list.
        if let [value] = args {
            let unit = crate::staged::strings::from_char_code_unit(value.as_number()?);
            if let Some(value) = self.heap.latin1_unit_string(unit) {
                return Some(value);
            }
            return self.string_from_units(&[unit]).ok();
        }
        let units = args
            .iter()
            .map(|value| {
                value
                    .as_number()
                    .map(crate::staged::strings::from_char_code_unit)
            })
            .collect::<Option<smallvec::SmallVec<[u16; 32]>>>()?;
        self.string_from_units(&units).ok()
    }

    pub(in crate::vm) fn string_from_units(&mut self, units: &[u16]) -> Result<Value, JsError> {
        if let &[unit] = units
            && let Some(value) = self.ascii_unit_string(unit)
        {
            return Ok(value);
        }
        Ok(self
            .heap
            .alloc_string(super::super::wtf16::JsString::from_units(units)))
    }

    /// The string of the one code unit `unit`, when it is ASCII (`Heap::ascii_unit_strings`).
    pub(in crate::vm) fn ascii_unit_string(&mut self, unit: u16) -> Option<Value> {
        let byte = u8::try_from(unit).ok().filter(u8::is_ascii)?;
        Some(self.ascii_byte_string(byte))
    }

    /// The string of the one ASCII byte `byte`.
    pub(in crate::vm) fn ascii_byte_string(&mut self, byte: u8) -> Value {
        // The byte's shared string once made (`Heap::alloc_unit_run`), with no string built
        // to find it.
        self.heap
            .alloc_unit_run(super::super::wtf16::Units::Ascii(&[byte]))
    }

    /// Content equality of two string values (`left` and a constant `right`) after bit identity failed.
    #[inline]
    pub fn equal_to_string_constant(&self, left: Value, right: Value) -> bool {
        matches!((self.heap.string(left), self.heap.string(right)), (Some(l), Some(r)) if l == r)
    }
}
