//! The String prototype's natives on a receiver's text: access, slicing, patterns, and building
//! (repeat, pad, case and concatenation), each routed to its own helper.
use super::super::wtf16;
use super::*;
use crate::staged::string_text;

/// The longest `repeat` result made by one copy of ASCII text (`Native::StringRepeat`).
const REPEAT_COPY_MAX_UNITS: usize = 4096;

/// The longest pad target, in units, that `padStart` and `padEnd` accept before a RangeError.
const PAD_TARGET_LIMIT: f64 = 64.0 * 1024.0 * 1024.0;

impl Vm {
    /// Runs the access native `native` (`charCodeAt`, `charAt`, slicing and the search family).
    pub(super) fn string_access_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::StringRaw => self.string_raw(p, args),
            Native::StringCharCodeAt => {
                let index = self.argument_integer(p, args, 0, 0)?;
                self.string_char_code_at_core(this, Value::number(index as f64))
                    .ok_or_else(|| JsError("string method receiver is not a string".into()))
            }
            Native::StringCharAt => {
                let index = self.argument_integer(p, args, 0, 0)?;
                self.string_char_at_core(this, Value::number(index as f64))
                    .ok_or_else(|| JsError("string method receiver is not a string".into()))
            }
            Native::StringSlice | Native::StringSubstring => {
                self.string_slice_native(p, native, this, args)
            }
            Native::StringSubstr => self.string_substr_native(p, this, args),
            Native::StringIndexOf
            | Native::StringLastIndexOf
            | Native::StringIncludes
            | Native::StringStartsWith
            | Native::StringEndsWith => self.string_search_general(p, native, this, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// `slice` and `substring`: the receiver's text cut between the two integer arguments.
    fn string_slice_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let text = self.string_receiver_text(this)?;
        let length = text.units().len() as i64;
        let start = self.argument_integer(p, args, 0, 0)?;
        let end = self.argument_integer(p, args, 1, length)?;
        self.string_substring(
            &text,
            crate::staged::string_search::cut(native, length, start, end),
        )
    }

    /// `substr`: the receiver's text from a start for a count of units.
    fn string_substr_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let text = self.string_receiver_text(this)?;
        let length = text.units().len() as i64;
        let start = self.argument_integer(p, args, 0, 0)?;
        let count = self.argument_integer(p, args, 1, crate::staged::string_search::SUBSTR_REST)?;
        self.string_substring(
            &text,
            crate::staged::string_search::cut(Native::StringSubstr, length, start, count),
        )
    }

    /// Routes the natives that search, transform or build the receiver's text; every other
    /// native goes on to `call_codec_or_number_native`.
    pub(super) fn call_string_transform_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::StringIsWellFormed
            | Native::StringToWellFormed
            | Native::StringReplace
            | Native::StringReplaceAll
            | Native::StringSplit
            | Native::StringTrim
            | Native::StringTrimStart
            | Native::StringTrimEnd
            | Native::StringMatch
            | Native::StringSearch
            | Native::StringMatchAll => self.string_pattern_native(p, native, this, args),
            Native::StringAt
            | Native::StringCodePointAt
            | Native::StringToUpperCase
            | Native::StringToLowerCase
            | Native::StringToLocaleUpperCase
            | Native::StringToLocaleLowerCase
            | Native::StringLocaleCompare
            | Native::StringConcat
            | Native::StringNormalize
            | Native::StringRepeat
            | Native::StringPadStart
            | Native::StringPadEnd => self.string_build_native(p, native, this, args),
            _ => self.call_codec_or_number_native(p, native, this, args),
        }
    }

    /// Runs the pattern native `native` (well-formedness, trimming, replace, split and match).
    pub(super) fn string_pattern_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::StringIsWellFormed | Native::StringToWellFormed => {
                self.string_well_formed(native, this)
            }
            // `string_replace_native` tries `replace_string_pattern` first.
            Native::StringReplace => self.string_replace_native(p, this, args, false),
            // `string_replace_native` tries `replace_string_pattern` first.
            Native::StringReplaceAll => self.string_replace_native(p, this, args, true),
            Native::StringSplit => self.string_split_native(p, this, args),
            Native::StringTrim | Native::StringTrimStart | Native::StringTrimEnd => {
                self.string_trim(native, this)
            }
            Native::StringMatch | Native::StringSearch => {
                self.string_match_or_search_native(p, native, this, args)
            }
            Native::StringMatchAll => self.string_match_all_native(p, this, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// Runs the building native `native` (repeat, pad and the basic transforms).
    pub(super) fn string_build_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::StringRepeat => self.string_repeat(p, this, args),
            Native::StringPadStart | Native::StringPadEnd => self.string_pad(p, native, this, args),
            Native::StringAt
            | Native::StringCodePointAt
            | Native::StringToUpperCase
            | Native::StringToLowerCase
            | Native::StringToLocaleUpperCase
            | Native::StringToLocaleLowerCase
            | Native::StringLocaleCompare
            | Native::StringConcat
            | Native::StringNormalize => self.string_basic_native(p, native, this, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// `isWellFormed` and `toWellFormed`: a narrow string holds no surrogate; a wide one is scanned
    /// in place for a lone one (`strings::lone_surrogate_row`), and a well-formed one is its own
    /// `toWellFormed`.
    fn string_well_formed(&mut self, native: Native, this: Value) -> Result<Value, JsError> {
        let text = self.string_receiver_text(this)?;
        let span = crate::staged::spans::concrete_span(text.units());
        let mut stage = crate::staged::Concrete::new(std::ptr::null());
        let lone = if span.form.wide() {
            crate::staged::strings::lone_surrogate_row(&mut stage, span.units, span.length, 0)
        } else {
            span.length
        };
        if native == Native::StringIsWellFormed {
            return Ok(Value::boolean(lone == span.length));
        }
        if lone == span.length {
            return Ok(this);
        }
        let mut well_formed = Vec::<u16>::with_capacity(span.length as usize);
        crate::staged::strings::to_well_formed_row(
            &mut stage,
            span.units,
            span.length,
            well_formed.as_mut_ptr() as u64,
        );
        // SAFETY: the row writes every one of the `length` units: each run is copied and
        // each lone surrogate replaced.
        unsafe { well_formed.set_len(span.length as usize) };
        self.string_from_units(&well_formed)
    }

    /// `trimStart`, `trimEnd` and `trim` of the receiver's text.
    fn string_trim(&mut self, native: Native, this: Value) -> Result<Value, JsError> {
        let Some(receiver) = self.core.heap.string(this).cloned() else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        let from_start = native != Native::StringTrimEnd;
        let from_end = native != Native::StringTrimStart;
        let range = match receiver.units() {
            wtf16::Units::Ascii(units) | wtf16::Units::Latin1(units) => {
                string_text::trim_range(units, from_start, from_end)
            }
            wtf16::Units::Wide(units) => string_text::trim_range(units, from_start, from_end),
        };
        self.string_substring(&receiver, range)
    }

    /// `repeat`: the receiver's text written `count` times.
    fn string_repeat(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(receiver) = self.core.heap.string(this).cloned() else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        let count = self.repeat_count(p, args)?;
        if receiver.len() == 0 {
            return Ok(if self.core.heap.is_string(this) {
                this
            } else {
                self.core.heap.alloc_string(receiver)
            });
        }
        let Some(size) = receiver.len().checked_mul(count) else {
            return Err(self.range_error(p, "Invalid string length".into()));
        };
        if size > wtf16::MAX_STRING_UNITS {
            return Err(self.range_error(p, "Invalid string length".into()));
        }
        if count == 1 && self.core.heap.is_string(this) {
            return Ok(this);
        }
        Ok(self.repeat_units(receiver, count, size))
    }

    /// The count `repeat` reads from its first argument: NaN is zero, and a negative or infinite
    /// count is a RangeError.
    fn repeat_count(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<usize, JsError> {
        let count = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if count.is_infinite() || count.trunc() < 0.0 {
            let count = self.to_string(p, Value::number(count))?;
            return Err(self.range_error(p, format!("Invalid count value: {count}")));
        }
        Ok(if count.is_nan() {
            0
        } else {
            count.trunc() as usize
        })
    }

    /// The `count` copies of `receiver`, `size` units long, as one result.
    fn repeat_units(&mut self, receiver: wtf16::JsString, count: usize, size: usize) -> Value {
        // Short ASCII text, as a pad or an indent: its bytes written once, in place
        // of the rope doubling a long result takes.
        if size <= REPEAT_COPY_MAX_UNITS
            && let Some(wtf16::Units::Ascii(bytes)) = receiver.existing_units()
        {
            let mut text = smallvec::SmallVec::<[u8; REPEAT_COPY_MAX_UNITS]>::from_elem(0, size);
            string_text::repeat_into(&mut text, bytes);
            return self.core.heap.alloc_ascii_run(&text);
        }
        self.core.heap.alloc_string(receiver.repeat(count))
    }

    /// `padStart` and `padEnd`: the receiver's text filled with the second argument up to the
    /// target length.
    fn string_pad(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(receiver) = self.core.heap.string(this).cloned() else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        let target = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        // A string that needs no padding is the receiver itself.
        if !target.is_finite() || target <= 0.0 {
            return Ok(this);
        }
        let target = target.trunc().min(PAD_TARGET_LIMIT) as usize;
        let Some(length) = string_text::pad_length(receiver.len(), target) else {
            return Ok(this);
        };
        let fill = match args.get(1).copied() {
            None | Some(Value::UNDEFINED) => {
                wtf16::JsString::from_ascii_bytes(string_text::PAD_FILL)
            }
            Some(value) => self.coerce_js_string(p, value)?,
        };
        self.pad_units(
            this,
            &receiver,
            &fill,
            length,
            native == Native::StringPadEnd,
        )
    }

    /// The receiver's text padded to `length` units with `fill`, at its end or its start; an
    /// empty fill leaves the receiver itself.
    fn pad_units(
        &mut self,
        this: Value,
        receiver: &wtf16::JsString,
        fill: &wtf16::JsString,
        length: usize,
        at_end: bool,
    ) -> Result<Value, JsError> {
        let fill_units = fill.units();
        if fill_units.is_empty() {
            return Ok(this);
        }
        // ASCII text and fill: the bytes written once, in order, into the result.
        if let (wtf16::Units::Ascii(text), wtf16::Units::Ascii(filler)) =
            (receiver.units(), fill_units)
        {
            let mut bytes = smallvec::SmallVec::<[u8; 32]>::from_elem(0, length);
            string_text::pad_into(&mut bytes, text, filler, at_end);
            return Ok(self.core.heap.alloc_ascii_run(&bytes));
        }
        let mut units = vec![0u16; length];
        string_text::pad_into(
            &mut units,
            &receiver.units().to_vec(),
            &fill_units.to_vec(),
            at_end,
        );
        self.string_from_units(&units)
    }
}
