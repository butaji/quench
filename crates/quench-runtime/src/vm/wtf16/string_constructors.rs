//! JsString: string constructors.

use super::*;

impl JsString {
    pub fn from_units(units: &[u16]) -> Self {
        Self::from_flat(flat_units(units))
    }

    /// The string of `units`, sharing their storage when it is already canonical.
    pub fn from_unit_run(units: Units<'_>) -> Self {
        match units {
            // SAFETY: `Units::Ascii` only views an ASCII `FlatUnits`, and every run of ASCII
            // bytes is UTF-8.
            Units::Ascii(bytes) => Self::from_flat(FlatUnits::ascii(unsafe {
                std::str::from_utf8_unchecked(bytes)
            })),
            Units::Latin1(bytes) => Self::from_flat(latin1_units(bytes)),
            Units::Wide(units) => Self::from_units(units),
        }
    }

    /// The string of at most `SHORT_ASCII_CAPACITY` ASCII `bytes`, held inline: the
    /// canonical storage `from_ascii_bytes` picks for them, with no length dispatch.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn short_ascii(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() <= SHORT_ASCII_CAPACITY && bytes.is_ascii());
        let mut inline = [0; SHORT_ASCII_CAPACITY];
        inline[..bytes.len()].copy_from_slice(bytes);
        Self {
            repr: Repr::Flat(FlatUnits::Short(ShortAscii {
                length: bytes.len() as u8,
                bytes: inline,
            })),
        }
    }

    /// Number::toString(10) of `value`, written on the stack: text this short is held inline.
    pub fn from_number(value: f64) -> Self {
        let mut text = crate::number_to_string::Short::new();
        crate::number_to_string::write(value, &mut text);
        // SAFETY: `write` appends ASCII only.
        Self::from_flat(FlatUnits::ascii(unsafe {
            std::str::from_utf8_unchecked(&text)
        }))
    }

    pub fn from_text(text: &str) -> Self {
        if text.is_ascii() {
            return Self::from_flat(FlatUnits::ascii(text));
        }
        Self::from_flat(non_ascii_text_units(text))
    }

    /// The units of `existing_flat` in place, read where the concatenation paths read them
    /// (an `Option::map` of `FlatUnits::view` stayed a call per read).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn existing_units(&self) -> Option<Units<'_>> {
        match &self.repr {
            Repr::Flat(units) => Some(units.view()),
            Repr::Shared(inner) => inner.flat.get().map(|units| units.view()),
        }
    }
}
