//! Dense Array.prototype.slice after the receiver and species checks.
//! Only immediate bounds can choose a range without calling guest code.

use crate::Value;
use std::ops::Range;

#[inline]
pub(crate) fn dense_range(args: &[Value], length: usize) -> Option<Range<usize>> {
    let start = slice_bound(args.first().copied(), 0, length)?;
    let end = slice_bound(args.get(1).copied(), length, length)?;
    Some(start..end.max(start))
}

/// A `slice` bound in place: `default` for an absent or undefined argument, an int32 clamped
/// as `relative_index` clamps it, any other immediate number through `relative_index`; `None`
/// for a value whose ToNumber could run guest code.
#[inline(always)]
fn slice_bound(value: Option<Value>, default: usize, length: usize) -> Option<usize> {
    let Some(value) = value.filter(|value| !value.is_undefined()) else {
        return Some(default);
    };
    match value.as_int() {
        Some(index) => Some(crate::staged::string_search::relative_bound(
            i64::from(index),
            length,
        )),
        None => Some(crate::units::relative_index(
            value.immediate_number()?,
            length,
        )),
    }
}
