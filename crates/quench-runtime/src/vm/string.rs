use super::*;
use crate::staged::string_replace::{self, Piece};
use crate::staged::strings::{ConcreteString, concrete_char_at, concrete_char_code_at};

mod html_and_raw;
mod installation;
mod regexp_dispatch;

enum StringReplacement {
    Callable(Value),
    Template(JsString),
}

const MATCH_ALL_FLAGS: &str = "g";

/// `String.prototype`'s methods with their lengths, in installation order: derived from the
/// rows of `native_rows`.
const STRING_METHODS: &[(&str, Native, f64)] = super::native_rows::STRING_METHODS;

struct StringHtmlMethod {
    name: &'static str,
    native: Native,
    tag: &'static str,
    attribute: Option<&'static str>,
}

const STRING_HTML_METHODS: &[StringHtmlMethod] = &[
    StringHtmlMethod {
        name: "anchor",
        native: Native::StringAnchor,
        tag: "a",
        attribute: Some("name"),
    },
    StringHtmlMethod {
        name: "big",
        native: Native::StringBig,
        tag: "big",
        attribute: None,
    },
    StringHtmlMethod {
        name: "blink",
        native: Native::StringBlink,
        tag: "blink",
        attribute: None,
    },
    StringHtmlMethod {
        name: "bold",
        native: Native::StringBold,
        tag: "b",
        attribute: None,
    },
    StringHtmlMethod {
        name: "fixed",
        native: Native::StringFixed,
        tag: "tt",
        attribute: None,
    },
    StringHtmlMethod {
        name: "fontcolor",
        native: Native::StringFontcolor,
        tag: "font",
        attribute: Some("color"),
    },
    StringHtmlMethod {
        name: "fontsize",
        native: Native::StringFontsize,
        tag: "font",
        attribute: Some("size"),
    },
    StringHtmlMethod {
        name: "italics",
        native: Native::StringItalics,
        tag: "i",
        attribute: None,
    },
    StringHtmlMethod {
        name: "link",
        native: Native::StringLink,
        tag: "a",
        attribute: Some("href"),
    },
    StringHtmlMethod {
        name: "small",
        native: Native::StringSmall,
        tag: "small",
        attribute: None,
    },
    StringHtmlMethod {
        name: "strike",
        native: Native::StringStrike,
        tag: "strike",
        attribute: None,
    },
    StringHtmlMethod {
        name: "sub",
        native: Native::StringSub,
        tag: "sub",
        attribute: None,
    },
    StringHtmlMethod {
        name: "sup",
        native: Native::StringSup,
        tag: "sup",
        attribute: None,
    },
];

const STRING_METHOD_ALIASES: &[(&str, &str)] =
    &[("trimLeft", "trimStart"), ("trimRight", "trimEnd")];
const HTML_ATTRIBUTE_QUOTE: u16 = b'"' as u16;
const HTML_QUOTE_ENTITY: &str = "&quot;";

pub(super) const fn string_native_length(native: Native) -> Option<f64> {
    let mut index = 0;
    while index < STRING_METHODS.len() {
        let (_, candidate, length) = STRING_METHODS[index];
        if candidate as u16 == native as u16 {
            return Some(length);
        }
        index += 1;
    }
    let mut index = 0;
    while index < STRING_HTML_METHODS.len() {
        let method = &STRING_HTML_METHODS[index];
        if method.native as u16 == native as u16 {
            return Some(if method.attribute.is_some() { 1.0 } else { 0.0 });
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
        let native = STRING_METHODS[index].1;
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

fn string_html_method(native: Native) -> Option<&'static StringHtmlMethod> {
    STRING_HTML_METHODS
        .iter()
        .find(|method| method.native == native)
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

    pub(super) fn string_basic_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if matches!(native, Native::StringAt | Native::StringCodePointAt) {
            let raw = self
                .to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?
                .trunc() as i64;
            // Strings are immutable: the receiver's units are read in place.
            let Some(receiver) = self.heap.string(this) else {
                return Err(JsError("string method receiver is not a string".into()));
            };
            let units = receiver.units();
            let from_end = native == Native::StringAt;
            let Some(index) = crate::staged::strings::relative_unit(units, raw, from_end) else {
                return Ok(Value::UNDEFINED);
            };
            if from_end {
                let first = units.at(index);
                return self.string_from_units(&[first]);
            }
            let Some(code_point) = crate::staged::strings::code_point_at(units, index) else {
                return Ok(Value::UNDEFINED);
            };
            return Ok(Value::number(f64::from(code_point)));
        }
        let Some(receiver) = self.heap.string(this).cloned() else {
            return Err(JsError("string method receiver is not a string".into()));
        };
        match native {
            Native::StringToUpperCase
            | Native::StringToLowerCase
            | Native::StringToLocaleUpperCase
            | Native::StringToLocaleLowerCase => {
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
                    let locale =
                        layer_hooks::canonical_locale_list(self, p, args.first().copied())?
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
                    text
                } else {
                    map_case(receiver.units(), str::to_lowercase)
                };
                Ok(self.heap.alloc_string(text))
            }
            Native::StringLocaleCompare => {
                let other =
                    self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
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
            // The receiver then each argument, converted in order: the one StringConcat step of
            // `+` and template literals (`string_concat`).
            Native::StringConcat => self.string_concat(p, 1 + args.len(), |_, part| {
                if part == 0 { this } else { args[part - 1] }
            }),
            Native::StringNormalize => {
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
            _ => unreachable!(),
        }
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
        Ok(self.heap.alloc_iterator(IteratorRecord {
            object: Self::empty_object(self.string_iterator_proto),
            source,
            kind: IteratorKind::String,
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt::default(),
        }))
    }
}

/// Applies a full case mapping to each well-formed run of `units`. A lone
/// surrogate has no case mapping and is not cased, so it maps to itself and
/// leaves the surrounding runs' casing contexts unchanged.
fn map_case(units: super::wtf16::Units<'_>, map: impl Fn(&str) -> String) -> JsString {
    let units = match units {
        super::wtf16::Units::Ascii(bytes) => {
            return JsString::from_str(&map(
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
            index += 2;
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
#[inline(always)]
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
    /// The one body of `String.prototype.charCodeAt`: the unit of the string `receiver` at
    /// `index`, NaN outside the string, surrogates raw. `None` where the receiver is no string
    /// or the index is no Number. Interpreter fast paths and the native both call this.
    #[inline(always)]
    pub fn string_char_code_at_core(&mut self, receiver: Value, index: Value) -> Option<Value> {
        let records = self.heap.string_record_base().unwrap_or(std::ptr::null());
        if let Some(code) = concrete_char_code_at(
            ConcreteString::Record {
                records,
                value: receiver,
            },
            index,
        ) {
            return Some(code);
        }
        // Any other flat text: the same row over its units, the semantics the tiers share.
        if let Some(code) = self
            .heap
            .flat_text(receiver)
            .and_then(|text| concrete_char_code_at(ConcreteString::Units(text.units()), index))
        {
            return Some(code);
        }
        let position = string_unit_index(index)?;
        let text = self.heap.string(receiver)?;
        let unit = usize::try_from(position)
            .ok()
            .and_then(|position| text.units().get(position));
        Some(unit.map_or_else(
            || Value::number(f64::NAN),
            |unit| Value::number(unit.into()),
        ))
    }

    /// The one body of `String.prototype.charAt`: the one-unit string of `receiver` at `index`,
    /// `""` outside the string, shared strings for ASCII units. `None` where the receiver is no
    /// string or the index is no Number. Interpreter fast paths and the native both call this.
    #[inline(always)]
    pub fn string_char_at_core(&mut self, receiver: Value, index: Value) -> Option<Value> {
        let records = self.heap.string_record_base().unwrap_or(std::ptr::null());
        let table = self
            .heap
            .ascii_unit_strings_base()
            .unwrap_or(std::ptr::null());
        if let Some(character) = concrete_char_at(
            ConcreteString::Record {
                records,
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
            .flat_text(receiver)
            .and_then(|text| concrete_char_at(ConcreteString::Units(text.units()), table, index))
        {
            return Some(character);
        }
        let position = string_unit_index(index)?;
        let unit = {
            let text = self.heap.string(receiver)?;
            usize::try_from(position)
                .ok()
                .and_then(|position| text.units().get(position))
        };
        Some(match unit {
            None => self.heap.alloc_string(JsString::from_units(&[])),
            Some(unit) => match self.ascii_unit_string(unit) {
                Some(value) => value,
                None => self.heap.alloc_string(JsString::from_units(&[unit])),
            },
        })
    }
}
