use super::native_rows::Holder;
use super::*;

mod brand_checks;
mod collection_construction;
mod entry_index_hashing;
mod installation;
pub(in crate::vm) mod method_calls;
use method_calls::{LookupNative, SetNative};
mod virtual_fields;
mod weak_collections;

pub(super) const MAP_ENTRY_KEY_INDEX: usize = 0;
pub(super) const MAP_ENTRY_VALUE_INDEX: usize = 1;
#[derive(Clone, Copy)]
enum CollectionEntries {
    Pairs,
    Values,
}
include!("collections_set_relations.rs");
#[path = "collections_set_relations/set_record_lookup.rs"]
mod set_record_lookup;
/// The brand of a collection or Date cell a receiver must hold (`Vm::require_brand`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Brand {
    Map,
    Set,
    WeakMap,
    WeakSet,
    Date,
}

pub(super) fn canonicalize_keyed_collection_key(key: Value) -> Value {
    if key.as_number() == Some(0.0) {
        Value::number(0.0)
    } else {
        key
    }
}

/// CanonicalizeKeyedCollectionKey: a Map key or Set value of -0 is stored as +0.
fn canonical_collection_key(key: Value) -> Value {
    if key.as_number() == Some(0.0) {
        Value::integer(0)
    } else {
        key
    }
}
