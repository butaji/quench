//! Indexed stores over dense and typed array views.

use crate::stage::{StencilStage, bound_stage};
use crate::codes::{MEM, TYPED_STORE_ROW};
use crate::places::{DEST, LEFT, Places, RIGHT, finish};
use crate::places_view::{ELEMENT_SITES, Viewed, entry_dense, entry_typed, typed_kind};
use crate::staged::stencil_rows::step_element_write_of;
use crate::words::{Out, S, payload};

/// An element store: the array is hole 0, the value hole 1, the index hole 2. A dense store is the
/// staged `ElementWrite`; an entry row's store is the same operation through the loop entry's view (`Viewed`).
#[inline(always)]
pub(super) fn store_row<const ENTRY: bool, const A: u8, const B: u8>(s: S) -> Out {
    if ENTRY {
        let view = entry_dense::<0>(payload(&s));
        let mut frame = Places::new::<MEM, A, B>(s).with_view(Viewed::new(DEST, view));
        match step_element_write_of(
            &mut StencilStage::from_hole(ELEMENT_SITES),
            &mut frame,
            LEFT,
            DEST,
            RIGHT,
        ) {
            Some(()) => Out::Next(frame.s),
            None => Out::Exit(frame.s),
        }
    } else {
        let mut frame = Places::new::<MEM, A, B>(s);
        let done = step_element_write_of(
            &mut bound_stage(&s, ELEMENT_SITES),
            &mut frame,
            LEFT,
            DEST,
            RIGHT,
        )
        .is_some();
        finish(frame, done)
    }
}

/// A typed element store of the Number operand (hole 1): the entry words' offset is hole 0, the index hole 2
/// (`Viewed` over the typed view of the kind).
#[inline(always)]
pub(super) fn typed_store_row<const KIND: u8, const ENTRY: bool, const A: u8, const B: u8>(
    s: S,
) -> Out {
    let mut places = Places::new::<MEM, A, B>(s);
    // An entry row's view is the loop entry's; any other proves the array's view (hole 0 its slot) for the kind.
    // A store the proof or the write declines (another kind, bytes another view shares, an index past
    // the count) takes the generic element row, which writes nothing before it decides.
    let view = if ENTRY {
        entry_typed::<KIND>(payload(&s), (0, TYPED_STORE_ROW))
    } else {
        typed_kind::<KIND>(TYPED_STORE_ROW)
            .and_then(|native| places.proved_typed_view(DEST, native, true))
    };
    let Some(view) = view else {
        return if ENTRY {
            Out::Exit(s)
        } else {
            store_row::<false, A, B>(s)
        };
    };
    let mut frame = places.with_view(Viewed::new(DEST, view));
    let written = step_element_write_of(
        &mut StencilStage::from_hole(ELEMENT_SITES),
        &mut frame,
        LEFT,
        DEST,
        RIGHT,
    );
    match written {
        Some(()) => Out::Next(frame.s),
        None if !ENTRY => store_row::<false, A, B>(s),
        None => Out::Exit(frame.s),
    }
}
