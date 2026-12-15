//! Decimal digit runs, the ASCII `0`-`9` bytes that Intl and BigInt rounding carry through.

/// Adds one to the ASCII decimal digits `digits`, carrying through the nines. Answers whether the
/// carry ran out of the first digit, in which case the caller writes the leading `1`.
pub fn increment_decimal_ascii(digits: &mut [u8]) -> bool {
    for digit in digits.iter_mut().rev() {
        if *digit < b'9' {
            *digit += 1;
            return false;
        }
        *digit = b'0';
    }
    true
}
