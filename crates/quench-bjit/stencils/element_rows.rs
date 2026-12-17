//! Indexed reads and stores over dense and typed array views.

use crate::stage::{StencilStage, bound_stage};
use crate::codes::{INDEX_ROW, MEM, TYPED_INDEX_LAST, TYPED_INDEX_ROW, TYPED_STORE_LAST, TYPED_STORE_ROW};
use crate::places::{DEST, LEFT, Places, RIGHT, deliver, finish};
use crate::places_view::{ELEMENT_SITES, Viewed, entry_dense, entry_typed, typed_kind};
use crate::staged::stencil_rows::{step_element_read_of, step_element_write_of};
use crate::words::{HOLE_A, Out, S, canonical, payload};

/// An element read: the array word is hole 1; an entry row's record offset is hole 1 too. A dense
/// read is the staged `ElementRead` (`key` the register at hole 2); an entry row's read is the same
/// operation through the loop entry's view (`Viewed` over `entry_dense`).
#[inline(always)]
fn index_row<const ENTRY: bool, const D: u8, const B: u8>(s: S, payload: usize) -> Out {
    if ENTRY {
        let view = entry_dense::<HOLE_A>(payload);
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

/// An element store: the array is hole 0, the value hole 1, the index hole 2. A dense store is the
/// staged `ElementWrite`; an entry row's store is the same operation through the loop entry's view (`Viewed`).
#[inline(always)]
fn store_row<const ENTRY: bool, const A: u8, const B: u8>(s: S, payload: usize) -> Out {
    if ENTRY {
        let view = entry_dense::<0>(payload);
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

/// A typed element read (`Viewed` over the typed view of the kind): the entry words' offset is hole 1, and the
/// Number is delivered as `Value::number` makes it.
#[inline(always)]
fn typed_index_row<const KIND: u8, const ENTRY: bool, const D: u8, const B: u8>(
    s: S,
    payload: usize,
) -> Out {
    let mut places = Places::new::<D, MEM, B>(s);
    // An entry row's view is the loop entry's; any other proves the array's view (hole 1 its slot) for the kind. A value
    // the proof or the read declines (another kind, an index past the count) takes the generic element row.
    let view = if ENTRY {
        entry_typed::<KIND>(payload, (HOLE_A, TYPED_INDEX_ROW))
    } else {
        typed_kind::<KIND>(TYPED_INDEX_ROW)
            .and_then(|native| places.proved_typed_view(LEFT, native, false))
    };
    let Some(view) = view else {
        return if ENTRY {
            Out::Exit(s)
        } else {
            index_row::<false, D, B>(s, payload)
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
        return index_row::<false, D, B>(s, payload);
    }
    // The entry's view is typed, so the Number is the double its bits hold, delivered canonical.
    match word {
        Some(word) => deliver::<D>(frame.s, canonical(f64::from_bits(word))),
        None => Out::Exit(frame.s),
    }
}

/// A typed element store of the Number operand (hole 1): the entry words' offset is hole 0, the index hole 2
/// (`Viewed` over the typed view of the kind).
#[inline(always)]
fn typed_store_row<const KIND: u8, const ENTRY: bool, const A: u8, const B: u8>(
    s: S,
    payload: usize,
) -> Out {
    let mut places = Places::new::<MEM, A, B>(s);
    // An entry row's view is the loop entry's; any other proves the array's view (hole 0 its slot) for the kind.
    // A store the proof or the write declines (another kind, bytes another view shares, an index past
    // the count) takes the generic element row, which writes nothing before it decides.
    let view = if ENTRY {
        entry_typed::<KIND>(payload, (0, TYPED_STORE_ROW))
    } else {
        typed_kind::<KIND>(TYPED_STORE_ROW)
            .and_then(|native| places.proved_typed_view(DEST, native, true))
    };
    let Some(view) = view else {
        return if ENTRY {
            Out::Exit(s)
        } else {
            store_row::<false, A, B>(s, payload)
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
        None if !ENTRY => store_row::<false, A, B>(s, payload),
        None => Out::Exit(frame.s),
    }
}

#[inline(always)]
pub(super) fn run<const KIND: u8, const ENTRY: bool, const D: u8, const A: u8, const B: u8>(
    s: S,
) -> Out {
    let payload = payload(&s);
    if const { KIND == INDEX_ROW } {
        index_row::<ENTRY, D, B>(s, payload)
    } else if const { (TYPED_INDEX_ROW <= KIND && KIND <= TYPED_INDEX_LAST) } {
        typed_index_row::<KIND, ENTRY, D, B>(s, payload)
    } else if const { (TYPED_STORE_ROW <= KIND && KIND <= TYPED_STORE_LAST) } {
        typed_store_row::<KIND, ENTRY, A, B>(s, payload)
    } else {
        store_row::<ENTRY, A, B>(s, payload)
    }
}
