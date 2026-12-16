//! The word a double backing holds for a Number.

/// The word a double backing holds for the Number `number`: its bits, NaN canonical, so a NaN
/// never reads back as the hole (`Elements::decode_double`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn double_word(number: f64) -> u64 {
    if number.is_nan() {
        f64::NAN.to_bits()
    } else {
        number.to_bits()
    }
}
