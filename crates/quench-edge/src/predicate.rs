//! The value facts' predicates, each a disjunction of `KINDS` rows. Private to this crate: a core crate cannot call them.

use crate::kind::{Kind, is_kind};

/// The kinds each fact admits: the predicate is "any of these rows holds".
const INT32: &[Kind] = &[Kind::Int32];
const NUMBER: &[Kind] = &[Kind::Int32, Kind::Double];
const STRING: &[Kind] = &[Kind::DirectString];
const FUNCTION: &[Kind] = &[Kind::DirectFunction];
/// The object families that are not callable: `value_type` tests functions first, so `Object` excludes them.
const OBJECT: &[Kind] = &[Kind::DirectObject, Kind::DirectArray, Kind::DirectPromise, Kind::DirectIterator];
/// The object family's plain record: `Family::Object`'s one kind.
const DIRECT_OBJECT: &[Kind] = &[Kind::DirectObject];

#[inline(always)]
fn any(raw: u64, kinds: &[Kind]) -> bool {
    kinds.iter().any(|&kind| is_kind(raw, kind))
}

#[inline(always)]
pub(crate) fn int32(raw: u64) -> bool {
    any(raw, INT32)
}

#[inline(always)]
pub(crate) fn number(raw: u64) -> bool {
    any(raw, NUMBER)
}

#[inline(always)]
pub(crate) fn string(raw: u64) -> bool {
    any(raw, STRING)
}

#[inline(always)]
pub(crate) fn function(raw: u64) -> bool {
    any(raw, FUNCTION)
}

#[inline(always)]
pub(crate) fn object(raw: u64) -> bool {
    any(raw, OBJECT)
}

#[inline(always)]
pub(crate) fn direct_object(raw: u64) -> bool {
    any(raw, DIRECT_OBJECT)
}
