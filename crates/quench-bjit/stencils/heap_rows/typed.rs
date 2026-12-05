//! The typed element views of the heap rows: the view a typed index or store row reads or writes through, which
//! the loop entry proved for an entry row, or the array's kind proves for any other.

use super::*;
use crate::places_view::{entry_typed, typed_kind};
use crate::staged::element_rows::ElementView;

/// The view of a typed index read of kind `KIND`: the loop entry's for an entry row, else the array's proved view.
#[inline(always)]
pub(super) fn typed_index_view<const KIND: u8, const ENTRY: bool>(
    places: &mut Places,
    payload: usize,
) -> Option<ElementView<u64>> {
    if ENTRY {
        entry_typed::<KIND>(payload, (HOLE_A, TYPED_INDEX_ROW))
    } else {
        typed_kind::<KIND>(TYPED_INDEX_ROW)
            .and_then(|native| places.proved_typed_view(LEFT, native, false))
    }
}

/// The view of a typed store of kind `KIND`: the loop entry's for an entry row, else the array's proved writable view.
#[inline(always)]
pub(super) fn typed_store_view<const KIND: u8, const ENTRY: bool>(
    places: &mut Places,
    payload: usize,
) -> Option<ElementView<u64>> {
    if ENTRY {
        entry_typed::<KIND>(payload, (0, TYPED_STORE_ROW))
    } else {
        typed_kind::<KIND>(TYPED_STORE_ROW)
            .and_then(|native| places.proved_typed_view(DEST, native, true))
    }
}
