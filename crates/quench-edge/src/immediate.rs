//! The language of an immediate word: the tags that alone decide a value's type. Moved from
//! `quench-runtime`'s `vm/type_predicates.rs` (`immediate_value_type`), which now maps this result.

use crate::encoding::{TAG_BOOL, TAG_DELETED, TAG_MASK, TAG_NULL, TAG_UNDEFINED};
use crate::predicate;

/// The immediate language of a word. A deleted marker reads as `Undefined`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Immediate {
    Undefined,
    Null,
    Boolean,
    Number,
}

/// `None` for a heap value or an internal marker other than the deleted one.
#[inline(always)]
pub fn immediate_kind(raw: u64) -> Option<Immediate> {
    if raw == TAG_UNDEFINED || raw == TAG_DELETED {
        Some(Immediate::Undefined)
    } else if raw == TAG_NULL {
        Some(Immediate::Null)
    } else if raw & TAG_MASK == TAG_BOOL {
        Some(Immediate::Boolean)
    } else if predicate::number(raw) {
        Some(Immediate::Number)
    } else {
        None
    }
}
