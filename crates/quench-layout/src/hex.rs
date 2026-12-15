//! The hexadecimal digits of code units, read the one way every crate reads them.

/// The radix of hexadecimal digits.
pub const HEXADECIMAL_RADIX: u32 = 16;

/// The value of the hexadecimal digit `unit` (`0`-`9`, `a`-`f` or `A`-`F`), or `None` for any
/// other code unit.
pub fn hex_value(unit: u16) -> Option<u8> {
    let digit = char::from_u32(u32::from(unit))?.to_digit(HEXADECIMAL_RADIX)?;
    u8::try_from(digit).ok()
}
