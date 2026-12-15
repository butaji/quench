//! The reads of a value word that yield its payload: a binary64 Number and a Boolean. The runtime's
//! `Value` methods delegate here, so the tag tests live once, in the edge.

use crate::encoding::{TAG_BOOL, TAG_MASK};
use crate::kind::{Kind, is_kind};

/// Whether `raw` is a Number stored as a double: no tag claims its bits.
#[inline(always)]
pub fn is_double(raw: u64) -> bool {
    is_kind(raw, Kind::Double)
}

/// The payload of a Boolean word, `None` for any other word.
#[inline(always)]
pub fn as_bool(raw: u64) -> Option<bool> {
    ((raw & TAG_MASK) == TAG_BOOL).then_some(raw & 1 != 0)
}
