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
#[path = "array_index/tests.rs"]
mod tests;
