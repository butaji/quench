//! The code checks a restore makes over the records it mapped, before the core reads them.

use super::*;
use crate::staged::record_heads::USER_FUNCTION_CODE;
use crate::heap::cell::{MAP_TAG, Native, SET_TAG};

/// Checks, at the edge of a restore, that every live record holds codes the runtime decodes: an
/// array's flag, a function's kind code, an iterator's codes and extension, a promise's codes and
/// rare part, and a collection's tag. The core reads these codes as valid after this, so a restored
/// heap whose codes fail is refused here, not decoded later.
pub(super) fn validate_restored_codes(heap: &Heap, bounds: SnapshotBounds) -> SnapshotResult<()> {
    match first_invalid_record(heap, bounds) {
        Some(message) => Err(SnapshotError(message.into())),
        None => Ok(()),
    }
}

/// The message of the first live record whose codes do not decode, if any.
fn first_invalid_record(heap: &Heap, bounds: SnapshotBounds) -> Option<&'static str> {
    let mut invalid: Option<&'static str> = None;
    heap.array_records.for_each_live(|_, array| {
        if !array.has_array_flag() {
            invalid = invalid.or(Some("snapshot array without its array flag"));
        }
    });
    heap.function_records.for_each_live(|_, function| {
        let code = function.kind.code;
        if code == USER_FUNCTION_CODE {
            // Other programs carry their own code in the snapshot.
            if let FunctionKind::User(crate::vm::ProgramId::MAIN, id) = function.kind()
                && id as usize >= bounds.main_functions
            {
                invalid = invalid.or(Some("snapshot closure refers to a missing main function"));
            }
        } else if Native::from_code(code).is_none() {
            invalid = invalid.or(Some("snapshot function kind code does not decode"));
        } else if !function.valid_native_name(bounds.atoms) {
            invalid = invalid.or(Some("invalid snapshot native name"));
        }
    });
    heap.iterator_records.for_each_live(|_, iterator| {
        if !iterator.has_valid_codes() {
            invalid = invalid.or(Some("snapshot iterator code does not decode"));
        }
    });
    heap.promise_records.for_each_live(|_, promise| {
        if !promise.record.has_valid_codes(&heap.promise_rare) {
            invalid = invalid.or(Some("snapshot promise code does not decode"));
        }
    });
    heap.collection_records.for_each_live(|_, collection| {
        if collection.tag != MAP_TAG && collection.tag != SET_TAG {
            invalid = invalid.or(Some("snapshot collection tag does not decode"));
        }
    });
    invalid
}
