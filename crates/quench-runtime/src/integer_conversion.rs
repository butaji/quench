//! ECMAScript integer conversions over already-converted numbers, shared by every builtin
//! and host that clamps an argument to a length.

/// ToIntegerOrInfinity of a Number: NaN and -0 become +0, an infinity stays, the rest
/// truncate toward zero.
#[inline]
pub fn to_integer_or_infinity(number: f64) -> f64 {
    if number.is_nan() {
        0.0
    } else {
        // Adding +0 turns the -0 of a truncated small negative into +0.
        number.trunc() + 0.0
    }
}

/// A relative index (`slice`, `at`, `copyWithin` and friends) resolved against `len`: a
/// negative count is from the end, and the result is clamped to `0..=len`.
#[inline]
pub fn relative_index(number: f64, len: usize) -> usize {
    // An infinity saturates to the widest integer, which clamps the same way.
    let bound = to_integer_or_infinity(number) as i64 as u64;
    let mut stage = crate::staged::Concrete::new();
    crate::staged::string_search::clamped_index(&mut stage, len as u64, bound, true) as usize
}

/// A relative bound of an array or typed-array method, read in place: `default` for an absent or
/// undefined argument, else `relative_index` of an immediate Number (an int32 is one); `None` for a
/// value whose ToNumber could run guest code.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn relative_value(value: Option<crate::Value>, default: usize, len: usize) -> Option<usize> {
    let Some(value) = value.filter(|value| !value.is_undefined()) else {
        return Some(default);
    };
    Some(relative_index(value.immediate_number()?, len))
}

/// ToLength of a Number: NaN and non-positive values are 0, the rest truncate and clamp to
/// `Number.MAX_SAFE_INTEGER`.
#[inline]
pub fn to_length(number: f64) -> usize {
    if number.is_nan() || number <= 0.0 {
        0
    } else {
        number.min(crate::units::MAX_SAFE_INTEGER) as usize
    }
}

/// ToIndex of a Number: `None` where it raises a RangeError (negative, infinite or past
/// `Number.MAX_SAFE_INTEGER` once truncated); the caller words its own error.
#[inline]
pub fn to_index(number: f64) -> Option<usize> {
    let integer = to_integer_or_infinity(number);
    (0.0..=crate::units::MAX_SAFE_INTEGER)
        .contains(&integer)
        .then_some(integer as usize)
}

#[cfg(test)]
#[path = "integer_conversion/tests.rs"]
mod tests;
