//! Dense Array.prototype.slice after the receiver and species checks.
//! Only immediate bounds can choose a range without calling guest code.

use crate::Value;
use crate::integer_conversion::relative_value;
use std::ops::Range;

#[inline]
pub(crate) fn dense_range(args: &[Value], length: usize) -> Option<Range<usize>> {
    let start = relative_value(args.first().copied(), 0, length)?;
    let end = relative_value(args.get(1).copied(), length, length)?;
    Some(start..end.max(start))
}
