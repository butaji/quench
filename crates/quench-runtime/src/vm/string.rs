use super::*;
use crate::staged::string_replace::{self, Piece};
use crate::staged::strings::{ConcreteString, concrete_char_at, concrete_char_code_at};
use html_methods::{
    HTML_ATTRIBUTE_QUOTE, HTML_QUOTE_ENTITY, STRING_HTML_METHODS, string_html_method,
};

mod html_and_raw;
mod html_methods;
mod installation;
mod regexp_dispatch;

enum StringReplacement {
    Callable(Value),
    Template(JsString),
}

const MATCH_ALL_FLAGS: &str = "g";

const STRING_METHODS: &[super::native_rows::NativeRow] =
    super::native_rows::Holder::StringPrototype.rows();

const STRING_METHOD_ALIASES: &[(Atom, Atom)] =
    &[(crate::vm::static_atoms::static_atom!("trimLeft"), crate::vm::static_atoms::static_atom!("trimStart")), (crate::vm::static_atoms::static_atom!("trimRight"), crate::vm::static_atoms::static_atom!("trimEnd"))];

pub(super) const fn string_native_length(native: Native) -> Option<u8> {
    let mut index = 0;
    while index < STRING_HTML_METHODS.len() {
        let method = &STRING_HTML_METHODS[index];
        if method.native as u16 == native as u16 {
            return Some(if method.attribute.is_some() { 1 } else { 0 });
        }
        index += 1;
    }
    None
}

/// What a native does with its receiver before it runs (`Vm::string_method_receiver`).
#[derive(Clone, Copy)]
enum StringReceiver {
    /// Takes it as it is.
    Kept,
    /// Requires it coercible to an object: the methods that dispatch on a RegExp argument.
    Coercible,
    /// Converts it to a string: the other `String.prototype` methods.
    Converted,
}

/// Each native's receiver rule, by discriminant, derived from the method tables: every native
/// call reads it.
const STRING_RECEIVERS: [StringReceiver; Native::COUNT as usize] = {
    let mut table = [StringReceiver::Kept; Native::COUNT as usize];
    let mut index = 0;
    while index < STRING_METHODS.len() {
        let native = STRING_METHODS[index].native;
        if !matches!(native, Native::StringToString | Native::StringValueOf) {
            table[native as usize] = StringReceiver::Converted;
        }
        index += 1;
    }
    let mut index = 0;
    while index < STRING_HTML_METHODS.len() {
        table[STRING_HTML_METHODS[index].native as usize] = StringReceiver::Converted;
        index += 1;
    }
    let coercible = [
        Native::StringMatch,
        Native::StringMatchAll,
        Native::StringReplace,
        Native::StringReplaceAll,
        Native::StringSearch,
        Native::StringSplit,
    ];
    let mut index = 0;
    while index < coercible.len() {
        table[coercible[index] as usize] = StringReceiver::Coercible;
        index += 1;
    }
    table
};

/// Whether `native` is one of the HTML string methods (`STRING_HTML_METHODS`).
pub(super) fn is_string_html_method(native: Native) -> bool {
    string_html_method(native).is_some()
}

impl Vm {
    pub(super) fn string_build_result(
        &mut self,
        p: &ResidualProgram,
        result: Result<JsString, super::wtf16::StringBuildError>,
    ) -> Result<JsString, JsError> {
        result.map_err(|error| {
            self.range_error(
                p,
                match error {
                    super::wtf16::StringBuildError::InvalidLength => "Invalid string length",
                    super::wtf16::StringBuildError::Allocation => "String allocation failed",
                }
                .into(),
            )
        })
    }

    pub(super) fn string_method_receiver(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
    ) -> Result<Value, JsError> {
        match STRING_RECEIVERS[native as usize] {
            StringReceiver::Kept => return Ok(receiver),
            StringReceiver::Coercible => {
                self.require_object_coercible(p, receiver)?;
                return Ok(receiver);
            }
            StringReceiver::Converted => {}
        }
        self.require_object_coercible(p, receiver)?;
        if self.heap.is_string(receiver) {
            return Ok(receiver);
        }
        let text = self.coerce_js_string(p, receiver)?;
        Ok(self.heap.alloc_string(text))
    }

    #[inline(never)]
    pub(super) fn string_basic_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if matches!(native, Native::StringAt | Native::StringCodePointAt) {
            return self.string_position_native(p, native, this, args);
        }
        if native == Native::StringConcat {
            if !self.heap.is_string(this) {
                return Err(JsError("string method receiver is not a string".into()));
            }
            // The receiver then each argument, converted in order: the one StringConcat step of
            // `+` and template literals (`string_concat`).
            return self.string_concat(p, 1 + args.len(), |_, part| {
                if part == 0 { this } else { args[part - 1] }
            });
        }
        let Some(receiver) = self.heap.string(this) else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        match native {
            Native::StringToUpperCase
            | Native::StringToLowerCase
            | Native::StringToLocaleUpperCase
            | Native::StringToLocaleLowerCase => {
                self.string_case_native(p, native, this, &receiver, args)
            }
            Native::StringLocaleCompare => self.string_locale_compare_native(p, &receiver, args),
            Native::StringNormalize => self.string_normalize_native(p, &receiver, args),
            _ => unreachable!(),
        }
    }

    /// `String.prototype.at` and `codePointAt`: the unit or code point of `this` at a position
    /// counted from the end (`at`) or the start (`codePointAt`), `undefined` outside the string.
    fn string_position_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let raw = self
            .to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?
            .trunc() as i64;
        // Strings are immutable: the receiver's units are read in place.
        let Some(units) = self.heap.string_units(this) else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        let from_end = native == Native::StringAt;
        let Some(index) = crate::staged::strings::relative_index(raw, units.len(), from_end) else {
            return Ok(Value::UNDEFINED);
        };
        if from_end {
            let first = units.at(index);
            return self.string_from_units(&[first]);
        }
        let Some(code_point) = crate::staged::strings::code_point_at(units, index) else {
            return Ok(Value::UNDEFINED);
        };
        Ok(Value::number(f64::from(code_point)))
    }

    /// The case mappings of `receiver`, the string `this` holds: the default one, or the
    /// locale's for the `toLocale…Case` methods.
    fn string_case_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        receiver: &JsString,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let upper = matches!(
            native,
            Native::StringToUpperCase | Native::StringToLocaleUpperCase
        );
        // Without locale tailoring, only a capital sigma's lowercase needs the
        // run-wise host mapping; an unchanged string is its own result.
        if matches!(
            native,
            Native::StringToUpperCase | Native::StringToLowerCase
        ) && let Some(mapped) = receiver.default_case(upper)
        {
            return Ok(match mapped {
                std::borrow::Cow::Borrowed(_) => this,
                std::borrow::Cow::Owned(text) => self.heap.alloc_string(text),
            });
        }
        let text = if matches!(
            native,
            Native::StringToLocaleUpperCase | Native::StringToLocaleLowerCase
        ) {
            self.locale_case_text(p, receiver, args, upper)?
        } else {
            map_case(receiver.units(), str::to_lowercase)
        };
        Ok(self.heap.alloc_string(text))
    }

    /// The locale-tailored case mapping of `receiver` for the first requested locale: Intl's
    /// when it is built, else the default mapping.
    fn locale_case_text(
        &mut self,
        p: &ResidualProgram,
        receiver: &JsString,
        args: &[Value],
        upper: bool,
    ) -> Result<JsString, JsError> {
        let locale = layer_hooks::canonical_locale_list(self, p, args.first().copied())?
            .into_iter()
            .next()
            .unwrap_or_else(|| "en-US".into());
        #[cfg(feature = "intl")]
        let text = map_case(receiver.units(), |text| {
            quench_intl::locale_case(text, &locale, upper)
        });
        // Without Intl's locale tailoring, a locale case mapping is the default one.
        #[cfg(not(feature = "intl"))]
        let text = {
            let _ = &locale;
            map_case(
                receiver.units(),
                if upper {
                    str::to_uppercase
                } else {
                    str::to_lowercase
                },
            )
        };
        Ok(text)
    }

    /// `String.prototype.localeCompare` of `receiver` with the first argument, under the
    /// collation the locales and options arguments name.
    fn string_locale_compare_native(
        &mut self,
        p: &ResidualProgram,
        receiver: &JsString,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let other = self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let collation = layer_hooks::locale_compare_collation(
            self,
            p,
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
            args.get(LOCALE_COMPARE_OPTIONS_ARGUMENT)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        Ok(Value::number(
            collation.compare(receiver.host_string(), other.host_string()),
        ))
    }

    /// `String.prototype.normalize` of `receiver` to the form the first argument names.
    fn string_normalize_native(
        &mut self,
        p: &ResidualProgram,
        receiver: &JsString,
        args: &[Value],
    ) -> Result<Value, JsError> {
        use unicode_normalization::UnicodeNormalization;
        let form = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let text = match form.as_str() {
            "NFC" | "undefined" => receiver.host_string().nfc().collect(),
            "NFD" => receiver.host_string().nfd().collect(),
            "NFKC" => receiver.host_string().nfkc().collect(),
            "NFKD" => receiver.host_string().nfkd().collect(),
            _ => return Err(self.range_error(p, "invalid normalization form".into())),
        };
        Ok(self.heap.alloc_string(text))
    }

    pub(super) fn string_iterator_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let source = match self.heap.get(this) {
            _ if self.heap.is_string(this) => this,
            _ => {
                let text = self.to_string(p, this)?;
                self.heap.alloc_string(text.into())
            }
        };
        Ok(self.heap.alloc_iterator(IteratorRecord::new(
            Self::empty_object(self.proto.string_iterator),
            source,
            IteratorKind::String.code(),
            crate::heap::IteratorExt::default(),
        )))
    }
}

/// Applies a full case mapping to each well-formed run of `units`. A lone
/// surrogate has no case mapping and is not cased, so it maps to itself and
/// leaves the surrounding runs' casing contexts unchanged.
fn map_case(units: super::wtf16::Units<'_>, map: impl Fn(&str) -> String) -> JsString {
    let units = match units {
        super::wtf16::Units::Ascii(bytes) => {
            return JsString::from_text(&map(
                std::str::from_utf8(bytes).expect("ASCII units are UTF-8")
            ));
        }
        // Latin-1 text is mapped as its UTF-16 units; the result is stored in canonical form.
        units => units.wide(),
    };
    let mut output = Vec::with_capacity(units.len());
    let flush = |run: &[u16], output: &mut Vec<u16>| {
        let text = String::from_utf16(run).expect("runs between lone surrogates are well formed");
        output.extend(map(&text).encode_utf16());
    };
    let mut start = 0;
    let mut index = 0;
    while let Some(&unit) = units.get(index) {
        let paired = crate::unicode::is_high_surrogate(unit)
            && units
                .get(index + 1)
                .is_some_and(|low| crate::unicode::is_low_surrogate(*low));
        if paired {
            index += super::wtf16::UNITS_PER_PAIR;
        } else if crate::unicode::is_surrogate(u32::from(unit)) {
            flush(&units[start..index], &mut output);
            output.push(unit);
            index += 1;
            start = index;
        } else {
            index += 1;
        }
    }
    flush(&units[start..], &mut output);
    JsString::from_units(&output)
}

/// The integral position of `charCodeAt` and `charAt` for a Number index: ToIntegerOrInfinity
/// of it (NaN is zero, the rest truncated). `None` for any other value, which the native
/// coerces, since ToNumber may run guest code.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn string_unit_index(index: Value) -> Option<i64> {
    if let Some(index) = index.as_int() {
        return Some(i64::from(index));
    }
    let number = index.as_number()?;
    Some(if number.is_nan() {
        0
    } else {
        number.trunc() as i64
    })
}

impl Vm {
    /// The steady body of `String.prototype.codePointAt` at a Number `index`, which needs no
    /// ToNumber: the native's own steps (`relative_index`, `code_point_at`), `undefined` outside the
    /// string. `None` where the receiver is no string or the index is no Number.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string_code_point_at_core(&mut self, receiver: Value, index: Value) -> Option<Value> {
        let raw = string_unit_index(index)?;
        let units = self.heap.string_units(receiver)?;
        Some(
            crate::staged::strings::relative_index(raw, units.len(), false)
                .and_then(|position| crate::staged::strings::code_point_at(units, position))
                .map_or(Value::UNDEFINED, |point| Value::number(f64::from(point))),
        )
    }

    /// The one body of `String.prototype.charCodeAt`: the unit of the string `receiver` at
    /// `index`, NaN outside the string, surrogates raw. `None` where the receiver is no string
    /// or the index is no Number. Interpreter fast paths and the native both call this.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string_char_code_at_core(&mut self, receiver: Value, index: Value) -> Option<Value> {
        if let Some(code) = concrete_char_code_at(
            ConcreteString::Record {
                stage: crate::staged::Concrete::reading(&self.heap),
                value: receiver,
            },
            index,
        ) {
            return Some(code);
        }
        // Any other flat text: the same row over its units, the semantics the tiers share.
        if let Some(code) = self
            .heap
            .existing_flat_text(receiver)
            .and_then(|text| concrete_char_code_at(ConcreteString::Units(text.units()), index))
        {
            return Some(code);
        }
        let position = string_unit_index(index)?;
        if !self.heap.is_string(receiver) {
            return None;
        }
        let unit = usize::try_from(position)
            .ok()
            .and_then(|position| self.heap.string_unit_at(receiver, position));
        Some(unit.map_or_else(
            || Value::number(f64::NAN),
            |unit| Value::number(unit.into()),
        ))
    }

    /// The one body of `String.prototype.charAt`: the one-unit string of `receiver` at `index`,
    /// `""` outside the string, shared strings for ASCII units. `None` where the receiver is no
    /// string or the index is no Number. Interpreter fast paths and the native both call this.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string_char_at_core(&mut self, receiver: Value, index: Value) -> Option<Value> {
        let table = self
            .heap
            .ascii_unit_strings_base()
            .unwrap_or(std::ptr::null());
        if let Some(character) = concrete_char_at(
            ConcreteString::Record {
                stage: crate::staged::Concrete::reading(&self.heap),
                value: receiver,
            },
            table,
            index,
        ) {
            return Some(character);
        }
        // Any other flat text: the same row over its units; a unit with no shared string yet
        // is made by the general steps below.
        if let Some(character) = self
            .heap
            .existing_flat_text(receiver)
            .and_then(|text| concrete_char_at(ConcreteString::Units(text.units()), table, index))
        {
            return Some(character);
        }
        self.char_at_general(receiver, index)
    }

    /// `charAt` past the shared rows: the one-unit string of `receiver` at `index`, made by the
    /// general steps, which may run guest code through `ToNumber`.
    #[cold]
    #[inline(never)]
    fn char_at_general(&mut self, receiver: Value, index: Value) -> Option<Value> {
        let position = string_unit_index(index)?;
        if !self.heap.is_string(receiver) {
            return None;
        }
        let unit = usize::try_from(position)
            .ok()
            .and_then(|position| self.heap.string_unit_at(receiver, position));
        Some(match unit {
            None => self.heap.alloc_string(JsString::from_units(&[])),
            Some(unit) => match self.ascii_unit_string(unit) {
                Some(value) => value,
                None => self.heap.alloc_string(JsString::from_units(&[unit])),
            },
        })
    }
}
