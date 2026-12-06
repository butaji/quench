//! The global text codecs and character-code natives: URI encoding and decoding, `escape` and
//! `unescape`, `String.fromCharCode`, `String.fromCodePoint` and `parseInt`.
use super::super::{number, string_extra};
use super::*;

impl Vm {
    /// Runs the codec native `native` on the call's arguments.
    pub(super) fn codec_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::EncodeUri
            | Native::EncodeUriComponent
            | Native::DecodeUri
            | Native::DecodeUriComponent => self.uri_codec_native(p, native, args),
            Native::GlobalEscape | Native::GlobalUnescape => self.escape_native(p, native, args),
            Native::StringFromCharCode => self.from_char_code_native(p, args),
            Native::StringFromCodePoint => self.from_code_point_native(p, args),
            Native::ParseInt => self.parse_int_native(p, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// Routes the codec, `Number` and `Math` natives to their helpers.
    pub(super) fn call_codec_or_number_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::EncodeUri
            | Native::EncodeUriComponent
            | Native::GlobalEscape
            | Native::GlobalUnescape
            | Native::DecodeUri
            | Native::DecodeUriComponent
            | Native::StringFromCharCode
            | Native::StringFromCodePoint
            | Native::ParseInt => self.codec_native(p, native, args),
            Native::NumberParseFloat | Native::NumberToLocaleString | Native::NumberString => {
                self.number_text_native(p, native, this, args)
            }
            Native::MathAtan2
            | Native::MathMin
            | Native::MathMax
            | Native::MathHypot
            | Native::MathImul
            | Native::MathSumPrecise
            | Native::MathRandom => self.math_native(p, native, args),
            native if number::is_math_unary(native) => self.math_native(p, native, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// `encodeURI`, `encodeURIComponent`, `decodeURI` and `decodeURIComponent`.
    fn uri_codec_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::EncodeUri | Native::EncodeUriComponent => {
                let value =
                    self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let encoded =
                    string_extra::encode_uri(&value, native == Native::EncodeUriComponent)
                        .map_err(|message| self.uri_error(p, message.into()))?;
                Ok(self.core.heap.alloc_string(encoded.into()))
            }
            Native::DecodeUri | Native::DecodeUriComponent => {
                let value =
                    self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let decoded =
                    string_extra::decode_uri(&value, native == Native::DecodeUriComponent)
                        .map_err(|message| self.uri_error(p, message.into()))?;
                Ok(self.core.heap.alloc_string(decoded))
            }
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// `escape` and `unescape`.
    fn escape_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let result = if native == Native::GlobalEscape {
            string_extra::escape(&value).into()
        } else {
            string_extra::unescape(&value)
        };
        Ok(self.core.heap.alloc_string(result))
    }

    /// `String.fromCharCode` of the arguments' code units.
    fn from_char_code_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(text) = self.from_char_code_numbers(args) {
            return Ok(text);
        }
        let mut units = Vec::with_capacity(args.len());
        for value in args {
            units.push(crate::staged::strings::from_char_code_unit(
                self.to_number(p, *value)?,
            ));
        }
        self.string_from_units(&units)
    }

    /// `String.fromCodePoint` of the arguments, each a code point in range.
    fn from_code_point_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut units = Vec::with_capacity(args.len());
        for value in args {
            let number = self.to_number(p, *value)?;
            if !number.is_finite()
                || number.fract() != 0.0
                || !(0.0..=crate::unicode::UNICODE_MAX_CODE_POINT as f64).contains(&number)
            {
                return Err(self.range_error(p, "invalid code point".into()));
            }
            crate::staged::strings::push_code_point_units(&mut units, number as u32);
        }
        self.string_from_units(&units)
    }

    /// `parseInt` of the first argument at the radix of the second.
    fn parse_int_native(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        // A string argument is read in place; any other is converted by ToString first.
        let text = if self.core.heap.is_string(value) {
            None
        } else {
            Some(self.to_string(p, value)?)
        };
        let radix = match args.get(1).copied() {
            Some(value) => crate::value::number_to_u32(self.to_number(p, value)?) as i32,
            None => 0,
        };
        if let Some(int) = self.decimal_parse_int(value, text.as_deref(), radix) {
            return Ok(Value::integer(int));
        }
        Ok(Value::number(match (&text, self.core.heap.string(value)) {
            (None, Some(string)) => {
                string.read_units(|units| string_extra::parse_integer_units(units, radix))
            }
            _ => string_extra::parse_integer(text.as_deref().unwrap_or_default(), radix),
        }))
    }

    /// The int32 `parseInt` reads from the decimal digits of `value` (its text, or the string
    /// itself read in place), when `radix` is decimal or absent; `None` otherwise.
    fn decimal_parse_int(&self, value: Value, text: Option<&str>, radix: i32) -> Option<i32> {
        if radix != 0 && radix as u32 != crate::units::DECIMAL_RADIX {
            return None;
        }
        // Radix 10 (or absent): the shared int32 form of the text (`staged::parse_int`), which the
        // b-jit's row answers too.
        match (text, self.core.heap.string(value)) {
            (None, Some(string)) => string.read_units(|units| {
                let span = crate::staged::spans::concrete_span(units);
                crate::staged::parse_int::decimal_int32_at(
                    span.form.wide(),
                    span.units,
                    span.length,
                )
            }),
            _ => text.and_then(|text| crate::staged::parse_int::decimal_int32(text.encode_utf16())),
        }
    }
}
