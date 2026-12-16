/// The array index `name` holds in canonical decimal form: the property keys that name
/// array elements (an integer below 2^32 - 1, without leading zeros).
pub fn array_index(name: &str) -> Option<u32> {
    decimal_index(name.as_bytes())
}

impl crate::vm::wtf16::JsString {
    /// Decimal indices are ASCII. Read the original units without materializing
    /// a host string, and rule out long ropes before asking for a flat view.
    pub(crate) fn array_index(&self) -> Option<u32> {
        if let Some(units) = self.existing_units() {
            return units.array_index();
        }
        if self.len() > MAX_INDEX_DIGITS {
            return None;
        }
        if let Some(host) = self.unflattened_host() {
            return array_index(host);
        }
        self.units().array_index()
    }
}

impl crate::vm::wtf16::Units<'_> {
    fn array_index(self) -> Option<u32> {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => decimal_index(bytes),
            Self::Wide(units) => decimal_index(units),
        }
    }
}

const MAX_INDEX_DIGITS: usize = u32::MAX.ilog10() as usize + 1;

fn decimal_index<T: Copy + Into<u16>>(units: &[T]) -> Option<u32> {
    let (&first, rest) = units.split_first()?;
    if units.len() > MAX_INDEX_DIGITS || (!rest.is_empty() && first.into() == u16::from(b'0')) {
        return None;
    }
    let mut index = 0_u32;
    for &unit in units {
        let digit = u32::from(unit.into().wrapping_sub(u16::from(b'0')));
        if digit >= crate::units::DECIMAL_RADIX {
            return None;
        }
        index = index
            .checked_mul(crate::units::DECIMAL_RADIX)?
            .checked_add(digit)?;
    }
    (index < u32::MAX).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::array_index;
    use crate::vm::wtf16::Units;

    #[test]
    fn index_spelling_is_independent_of_storage() {
        for (text, expected) in [
            ("", None),
            ("0", Some(0)),
            ("00", None),
            ("01", None),
            ("+1", None),
            ("-0", None),
            ("1.0", None),
            ("12", Some(12)),
            ("4294967294", Some(u32::MAX - 1)),
            ("4294967295", None),
            ("4294967296", None),
            ("10000000000", None),
        ] {
            let wide: Vec<_> = text.encode_utf16().collect();
            assert_eq!(array_index(text), expected);
            assert_eq!(Units::Ascii(text.as_bytes()).array_index(), expected);
            assert_eq!(Units::Latin1(text.as_bytes()).array_index(), expected);
            assert_eq!(Units::Wide(&wide).array_index(), expected);
        }
    }

    #[test]
    fn only_ascii_decimal_units_are_digits() {
        assert_eq!(Units::Latin1(&[0xb2]).array_index(), None);
        for unit in [0x0130, 0xd800, 0xff11] {
            assert_eq!(Units::Wide(&[unit]).array_index(), None);
        }
    }
}
