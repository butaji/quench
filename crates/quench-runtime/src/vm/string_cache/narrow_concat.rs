//! `StringConcat` of narrow parts: Numbers, immediates and flat ASCII or Latin-1 strings, measured
//! once and written into one allocation.

use super::*;

/// The ToString text of the immediate values a concatenation joins without a heap string.
const TRUE_TEXT: &[u8] = b"true";
const FALSE_TEXT: &[u8] = b"false";
const NULL_TEXT: &[u8] = b"null";
const UNDEFINED_TEXT: &[u8] = b"undefined";

/// The longest result `ascii_string_concat` makes: the longest text a string copies whole
/// (`JsString::copies_whole`); a longer one is a rope of its parts.
const STRING_CONCAT_MAX_BYTES: usize = 512;

/// The texts of a concatenation's Numbers that are not int32s, formatted once when measured and
/// written from here in order; an int32 is measured by its digits and written in place.
type DoubleTexts = smallvec::SmallVec<[crate::number_to_string::Short; 1]>;

impl Vm {
    /// `string_concat` of parts that are numbers, booleans, null, undefined and flat ASCII or
    /// Latin-1 strings, short together: the total length is measured first (`narrow_part_len`),
    /// then each part is written once straight into the result's storage, one allocation: ASCII
    /// storage (`JsString::from_ascii_filled`) unless a Latin-1 part holds a unit past U+007F, in
    /// which case it is Latin-1 storage (`JsString::from_latin1_filled`). `None` for any other
    /// part, which `converted_string_concat` converts, or for a result past `STRING_CONCAT_MAX_BYTES`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn ascii_string_concat(
        &self,
        count: usize,
        part: impl Fn(&Self, usize) -> Value,
    ) -> Option<JsString> {
        let mut doubles = DoubleTexts::new();
        let (length, latin1) = self.measure_concat_parts(count, &part, &mut doubles)?;
        let fill = |out: &mut [std::mem::MaybeUninit<u8>]| {
            self.fill_concat_parts(count, &doubles, &part, out);
        };
        Some(if latin1 {
            JsString::from_latin1_filled(length, fill)
        } else {
            JsString::from_ascii_filled(length, fill)
        })
    }

    /// The total byte length of the parts of `ascii_string_concat`, and whether a flat Latin-1
    /// part holds a unit past U+007F: an int32 counts its digits, any other Number is formatted
    /// once into `doubles`. `None` for a part that does not join, or for a total past
    /// `STRING_CONCAT_MAX_BYTES`.
    fn measure_concat_parts(
        &self,
        count: usize,
        part: &impl Fn(&Self, usize) -> Value,
        doubles: &mut DoubleTexts,
    ) -> Option<(usize, bool)> {
        let mut length = 0;
        let mut latin1 = false;
        for index in 0..count {
            let value = part(self, index);
            length += if let Some(int) = value.as_int() {
                int_text_len(int)
            } else if let Some(number) = value.as_number() {
                let text = number_text(number);
                let text_length = text.len();
                doubles.push(text);
                text_length
            } else {
                let (part_length, past_ascii) = self.narrow_part_len(value)?;
                latin1 |= past_ascii;
                part_length
            };
            if length > STRING_CONCAT_MAX_BYTES {
                return None;
            }
        }
        Some((length, latin1))
    }

    /// Writes the parts into `out` in order: an int32's digits in place, any other Number from its
    /// measured `doubles` text, each other part by `write_narrow_part`. The parts fill exactly the
    /// length measured for them.
    fn fill_concat_parts(
        &self,
        count: usize,
        doubles: &[crate::number_to_string::Short],
        part: &impl Fn(&Self, usize) -> Value,
        out: &mut [std::mem::MaybeUninit<u8>],
    ) {
        let (mut at, mut double) = (0, doubles.iter());
        for index in 0..count {
            let value = part(self, index);
            at = if let Some(int) = value.as_int() {
                put_text(out, at, itoa::Buffer::new().format(int).as_bytes())
            } else if value.as_number().is_some() {
                put_text(out, at, double.next().expect("a measured text per Number"))
            } else {
                self.write_narrow_part(value, out, at)
            };
        }
        assert_eq!(at, out.len(), "the parts fill the length measured for them");
    }

    /// The byte length `write_narrow_part` writes for the part `value`, which is not a Number, and
    /// whether that text holds a unit past U+007F (Latin-1 text that is not ASCII); `None` for a
    /// part that is not flat ASCII or Latin-1 text, which the concatenation does not join.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn narrow_part_len(&self, value: Value) -> Option<(usize, bool)> {
        if let Some(boolean) = value.as_bool() {
            return Some((
                if boolean {
                    TRUE_TEXT.len()
                } else {
                    FALSE_TEXT.len()
                },
                false,
            ));
        }
        if value.is_null() {
            return Some((NULL_TEXT.len(), false));
        }
        if value.is_undefined() {
            return Some((UNDEFINED_TEXT.len(), false));
        }
        match self.heap.existing_flat_text(value)? {
            crate::heap::FlatText::Record(super::super::wtf16::Units::Ascii(bytes)) => {
                Some((bytes.len(), false))
            }
            crate::heap::FlatText::Record(super::super::wtf16::Units::Latin1(bytes)) => {
                Some((bytes.len(), !bytes.is_ascii()))
            }
            crate::heap::FlatText::Record(super::super::wtf16::Units::Wide(_)) => None,
            crate::heap::FlatText::Small(small) => Some((small.len(), false)),
        }
    }

    /// Writes the text of the part `value`, which is not a Number, into `out` at `at`, returning
    /// the offset past it, one byte per unit. The part was measured by `narrow_part_len`, so it
    /// is flat ASCII or Latin-1 text.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn write_narrow_part(
        &self,
        value: Value,
        out: &mut [std::mem::MaybeUninit<u8>],
        at: usize,
    ) -> usize {
        if let Some(boolean) = value.as_bool() {
            return put_text(out, at, if boolean { TRUE_TEXT } else { FALSE_TEXT });
        }
        if value.is_null() {
            return put_text(out, at, NULL_TEXT);
        }
        if value.is_undefined() {
            return put_text(out, at, UNDEFINED_TEXT);
        }
        match self.heap.flat_text(value) {
            Some(crate::heap::FlatText::Record(
                super::super::wtf16::Units::Ascii(bytes)
                | super::super::wtf16::Units::Latin1(bytes),
            )) => put_text(out, at, bytes),
            Some(crate::heap::FlatText::Small(small)) => put_text(out, at, small),
            _ => unreachable!("`narrow_part_len` measured this part as flat ASCII or Latin-1"),
        }
    }
}

/// The length of an int32's decimal text, its sign included.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int_text_len(int: i32) -> usize {
    let digits = int
        .unsigned_abs()
        .checked_ilog10()
        .map_or(1, |log| log as usize + 1);
    usize::from(int < 0) + digits
}

/// Number::toString(10) of `number` as ASCII text, held on the stack.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_text(number: f64) -> crate::number_to_string::Short {
    let mut text = crate::number_to_string::Short::new();
    crate::number_to_string::write(number, &mut text);
    text
}

/// Copies `bytes` into `out` at `at`, returning the offset past them.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn put_text(out: &mut [std::mem::MaybeUninit<u8>], at: usize, bytes: &[u8]) -> usize {
    let target = &mut out[at..at + bytes.len()];
    // SAFETY: `target` has exactly `bytes.len()` slots, which `bytes` cannot overlap (it is a
    // borrow of the heap, a constant or a formatting buffer, never of `out`); `u8` and
    // `MaybeUninit<u8>` share a layout, so the copy initializes the slots.
    unsafe {
        std::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            target.as_mut_ptr().cast::<u8>(),
            bytes.len(),
        )
    };
    at + bytes.len()
}

pub(super) enum CoercedPart {
    Existing(Value),
    Built(JsString),
}

impl Vm {
    pub(super) fn converted_concat_impl(
        &mut self,
        p: &ResidualProgram,
        count: usize,
        part: impl Fn(&Self, usize) -> Value,
    ) -> Result<Value, JsError> {
        let parts = self.coerce_concat_parts(p, count, part)?;
        self.fold_coalesced_concat_parts(p, parts)
    }

    fn coerce_concat_parts(
        &mut self,
        p: &ResidualProgram,
        count: usize,
        part: impl Fn(&Self, usize) -> Value,
    ) -> Result<smallvec::SmallVec<[CoercedPart; STRING_CONCAT_INLINE_PARTS]>, JsError> {
        let mut parts = smallvec::SmallVec::<[CoercedPart; STRING_CONCAT_INLINE_PARTS]>::new();
        let mut total = 0usize;
        for index in 0..count {
            let value = part(self, index);
            let (item, part_len) = if self.heap.is_string(value) {
                let len = self.heap.string_len_without_flatten(value).unwrap_or(0);
                (CoercedPart::Existing(value), len)
            } else {
                let text = self.coerce_js_string(p, value)?;
                let len = text.len();
                (CoercedPart::Built(text), len)
            };
            total = total.saturating_add(part_len);
            if part_len > 0 {
                parts.push(item);
            }
        }
        if total > wtf16::MAX_STRING_UNITS {
            return Err(self.range_error(p, "Invalid string length".into()));
        }
        Ok(parts)
    }

    fn fold_coalesced_concat_parts(
        &mut self,
        p: &ResidualProgram,
        parts: smallvec::SmallVec<[CoercedPart; STRING_CONCAT_INLINE_PARTS]>,
    ) -> Result<Value, JsError> {
        if parts.is_empty() {
            return Ok(self.heap.alloc_string(JsString::from_units(&[])));
        }
        let mut pending = smallvec::SmallVec::<[CoercedPart; STRING_CONCAT_INLINE_PARTS]>::new();
        let mut pending_len = 0usize;
        let mut acc: Option<Value> = None;
        for item in parts {
            let len = self.coerced_part_len(&item);
            if !pending.is_empty() && pending_len + len > wtf16::ROPE_LEAF_MAX_UNITS {
                let leaf = self.flush_short_concat_run(p, &mut pending)?;
                acc = Some(self.join_concat_acc(acc, leaf));
                pending_len = 0;
            }
            if len > wtf16::ROPE_LEAF_MAX_UNITS {
                let leaf = self.coerced_part_value(item);
                acc = Some(self.join_concat_acc(acc, leaf));
            } else {
                pending_len += len;
                pending.push(item);
            }
        }
        if !pending.is_empty() {
            let leaf = self.flush_short_concat_run(p, &mut pending)?;
            acc = Some(self.join_concat_acc(acc, leaf));
        }
        Ok(acc.expect("non-empty coalesced parts produce a string Value"))
    }

    fn coerced_part_len(&self, item: &CoercedPart) -> usize {
        match item {
            CoercedPart::Existing(value) => self.heap.string_len_without_flatten(*value).unwrap_or(0),
            CoercedPart::Built(text) => text.len(),
        }
    }

    fn coerced_part_value(&mut self, item: CoercedPart) -> Value {
        match item {
            CoercedPart::Existing(value) => value,
            CoercedPart::Built(text) => self.heap.alloc_string(text),
        }
    }

    fn join_concat_acc(&mut self, acc: Option<Value>, leaf: Value) -> Value {
        match acc {
            None => leaf,
            Some(prev) => self.heap.alloc_rope_pair(prev, leaf),
        }
    }

    fn flush_short_concat_run(
        &mut self,
        p: &ResidualProgram,
        pending: &mut smallvec::SmallVec<[CoercedPart; STRING_CONCAT_INLINE_PARTS]>,
    ) -> Result<Value, JsError> {
        if pending.len() == 1 {
            return Ok(self.coerced_part_value(pending.pop().expect("len == 1")));
        }
        let mut texts = smallvec::SmallVec::<[JsString; STRING_CONCAT_INLINE_PARTS]>::new();
        for item in pending.drain(..) {
            texts.push(match item {
                CoercedPart::Existing(value) => self.heap.string(value).expect("string part"),
                CoercedPart::Built(text) => text,
            });
        }
        let joined = self.string_build_result(p, JsString::concat_all(&texts))?;
        Ok(self.heap.alloc_string(joined))
    }
}
