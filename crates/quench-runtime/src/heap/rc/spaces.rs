//! Dispatch from a counted value to its record space: `locate`, and the macros that run a
//! body on the space of a record family.

use super::*;

/// The record space of a counted value and its id there (`RecordSpaceId`, the family numbering
/// `Heap::record_families` shares).
#[inline(always)]
pub(super) fn locate(value: Value) -> Option<(RecordSpaceId, RecordId)> {
    if !value.is_heap() {
        None
    } else if let Some(id) = value.direct_object_index() {
        Some((RecordSpaceId::Object, id))
    } else if let Some(id) = value.direct_array_index() {
        Some((RecordSpaceId::Array, id))
    } else if let Some(id) = value.direct_function_index() {
        Some((RecordSpaceId::Function, id))
    } else if let Some(id) = value.direct_promise_index() {
        Some((RecordSpaceId::Promise, id))
    } else if let Some(id) = value.direct_await_index() {
        Some((RecordSpaceId::Await, id))
    } else if let Some(id) = value.direct_iterator_index() {
        Some((RecordSpaceId::Iterator, id))
    } else if let Some(id) = value.direct_collection_index() {
        Some((RecordSpaceId::Collection, id))
    } else {
        locate_string_or_v128(value)
    }
}

/// `locate` for a heap value that is neither a fixed-family record nor a collection: a string
/// (a small one takes its own space) or a 128-bit vector.
fn locate_string_or_v128(value: Value) -> Option<(RecordSpaceId, RecordId)> {
    if let Some(id) = value.direct_string_index() {
        Some(match small_strings::small_string_local(id) {
            Some(local) => (RecordSpaceId::SmallString, local),
            None => (RecordSpaceId::String, id),
        })
    } else {
        value
            .direct_v128_index()
            .map(|id| (RecordSpaceId::V128, id))
    }
}

/// `with_space!`'s arms, one per record family (`for_each_record_space!`): `$body` runs with
/// `$space` bound to the family's space, shared.
macro_rules! with_space_arms {
    ($heap:tt, $family:tt, $space:tt, $body:tt ; $($family_id:ident = $field:ident : $space_ty:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        match $family {
            $(RecordSpaceId::$family_id => { let $space = &$heap.$field; $body })*
        }
    };
}

/// `with_space_mut!`'s arms: as `with_space_arms`, with the space mutable.
macro_rules! with_space_mut_arms {
    ($heap:tt, $family:tt, $space:tt, $body:tt ; $($family_id:ident = $field:ident : $space_ty:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        match $family {
            $(RecordSpaceId::$family_id => { let $space = &mut $heap.$field; $body })*
        }
    };
}

/// Runs `$body` with `$space` bound to the record space of family `$family` (`locate`).
macro_rules! with_space {
    ($heap:expr, $family:expr, |$space:ident| $body:expr) => {
        for_each_record_space!(with_space_arms, $heap, $family, $space, $body)
    };
}

/// `with_space!`, mutably.
macro_rules! with_space_mut {
    ($heap:expr, $family:expr, |$space:ident| $body:expr) => {
        for_each_record_space!(with_space_mut_arms, $heap, $family, $space, $body)
    };
}

/// Runs `$body` once for each record space, mutably, with its value constructor.
macro_rules! for_each_space_mut {
    ($heap:expr, |$space:ident, $handle:ident| $body:expr) => {{
        {
            let $space = &mut $heap.object_records;
            let $handle: fn(RecordId) -> Value = Value::direct_object;
            $body
        }
        {
            let $space = &mut $heap.array_records;
            let $handle: fn(RecordId) -> Value = Value::direct_array;
            $body
        }
        {
            let $space = &mut $heap.function_records;
            let $handle: fn(RecordId) -> Value = Value::direct_function;
            $body
        }
        {
            let $space = &mut $heap.promise_records;
            let $handle: fn(RecordId) -> Value = Value::direct_promise;
            $body
        }
        {
            let $space = &mut $heap.await_records;
            let $handle: fn(RecordId) -> Value = Value::direct_await;
            $body
        }
        {
            let $space = &mut $heap.iterator_records;
            let $handle: fn(RecordId) -> Value = Value::direct_iterator;
            $body
        }
        {
            let $space = &mut $heap.collection_records;
            let $handle: fn(RecordId) -> Value = Value::direct_collection;
            $body
        }
        {
            let $space = &mut $heap.string_records;
            let $handle: fn(RecordId) -> Value = Value::direct_string;
            $body
        }
        {
            let $space = &mut $heap.small_strings;
            let $handle: fn(RecordId) -> Value = small_strings::small_string_value;
            $body
        }
        {
            let $space = &mut $heap.v128_records;
            let $handle: fn(RecordId) -> Value = Value::direct_v128;
            $body
        }
        {
            let $space = &mut $heap.wasm_gc_records;
            let $handle: fn(RecordId) -> Value = Value::direct_wasm_gc;
            $body
        }
    }};
}
