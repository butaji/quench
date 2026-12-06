//! The view the typed element rows run their operation through: the loop entry's typed view for an entry row, else the
//! array's view proved for the row's kind.

use super::*;
use crate::bytecode::Register;
use crate::places_view::{entry_typed, typed_kind};
use crate::staged::element_rows::ElementView;

/// The typed view of a typed element row. An entry row takes the loop entry's view (its words at the site `at` names,
/// counted for the kind from `first`); any other proves the view of the array in `array` for the kind, writable for a
/// store. `None` where the proof or the kind declines.
#[inline(always)]
pub(super) fn typed_element_view<const KIND: u8, const ENTRY: bool>(
    places: &mut Places,
    payload: usize,
    (at, first): (u8, u8),
    (array, writable): (Register, bool),
) -> Option<ElementView<u64>> {
    if ENTRY {
        entry_typed::<KIND>(payload, (at, first))
    } else {
        typed_kind::<KIND>(first)
            .and_then(|native| places.proved_typed_view(array, native, writable))
    }
}
