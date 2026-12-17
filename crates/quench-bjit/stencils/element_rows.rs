//! Indexed reads over dense and typed array views.

use crate::stage::{StencilStage, bound_stage};
use crate::codes::{MEM, TYPED_INDEX_ROW};
use crate::places::{DEST, LEFT, Places, RIGHT, deliver};
use crate::places_view::{ELEMENT_SITES, Viewed, entry_dense, entry_typed, typed_kind};
use crate::staged::stencil_rows::step_element_read_of;
use crate::words::{HOLE_A, Out, S, canonical, payload};

/// An element read: the array word is hole 1; an entry row's record offset is hole 1 too. A dense
/// read is the staged `ElementRead` (`key` the register at hole 2); an entry row's read is the same
/// operation through the loop entry's view (`Viewed` over `entry_dense`).
#[inline(always)]
pub(super) fn index_row<const ENTRY: bool, const D: u8, const B: u8>(s: S) -> Out {
    if ENTRY {
        let view = entry_dense::<HOLE_A>(payload(&s));
        let mut frame = Places::new::<D, MEM, B>(s).with_view(Viewed::new(LEFT, view));
        match step_element_read_of(
            &mut StencilStage::from_hole(ELEMENT_SITES),
            &mut frame,
            LEFT,
            RIGHT,
            DEST,
        ) {
            Some(word) => deliver::<D>(frame.s, word),
            None => Out::Exit(frame.s),
        }
    } else {
        let mut frame = Places::new::<D, MEM, B>(s);
        match step_element_read_of(
            &mut bound_stage(&s, ELEMENT_SITES),
            &mut frame,
            LEFT,
            RIGHT,
            DEST,
        ) {
            Some(word) => deliver::<D>(frame.s, word),
            None => Out::Exit(frame.s),
        }
    }
}

/// A typed element read (`Viewed` over the typed view of the kind): the entry words' offset is hole 1, and the
/// Number is delivered as `Value::number` makes it.
#[inline(always)]
pub(super) fn typed_index_row<const KIND: u8, const ENTRY: bool, const D: u8, const B: u8>(
    s: S,
) -> Out {
    let mut places = Places::new::<D, MEM, B>(s);
    // An entry row's view is the loop entry's; any other proves the array's view (hole 1 its slot) for the kind. A value
    // the proof or the read declines (another kind, an index past the count) takes the generic element row.
    let view = if ENTRY {
        entry_typed::<KIND>(payload(&s), (HOLE_A, TYPED_INDEX_ROW))
    } else {
        typed_kind::<KIND>(TYPED_INDEX_ROW)
            .and_then(|native| places.proved_typed_view(LEFT, native, false))
    };
    let Some(view) = view else {
        return if ENTRY {
            Out::Exit(s)
        } else {
            index_row::<false, D, B>(s)
        };
    };
    let mut frame = places.with_view(Viewed::new(LEFT, view));
    let word = step_element_read_of(
        &mut StencilStage::from_hole(ELEMENT_SITES),
        &mut frame,
        LEFT,
        RIGHT,
        DEST,
    );
    if word.is_none() && !ENTRY {
        return index_row::<false, D, B>(s);
    }
    // The entry's view is typed, so the Number is the double its bits hold, delivered canonical.
    match word {
        Some(word) => deliver::<D>(frame.s, canonical(f64::from_bits(word))),
        None => Out::Exit(frame.s),
    }
}
