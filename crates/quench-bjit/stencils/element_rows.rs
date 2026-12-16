//! The element rows of the heap rows: dense and typed array reads and stores, the array and typed-array lengths, the
//! array append, and the dispatch of the element family.

use crate::stage::{StencilStage, bound_stage};
use crate::codes::{
    APPEND_ROW, ARRAY_ROW, INDEX_ROW, LENGTH_ROW, MEM, TYPED_INDEX_LAST, TYPED_INDEX_ROW,
    TYPED_LENGTH_ROW, TYPED_STORE_LAST, TYPED_STORE_ROW,
};
use crate::places::{DEST, LEFT, Places, RIGHT, deliver, finish, finish_fast};
use crate::places_view::{ELEMENT_SITES, Viewed, entry_dense, entry_typed, typed_kind};
use crate::staged::stencil_rows::{
    step_array_append_of, step_array_length_of, step_direct_array_of, step_element_read_of,
    step_element_write_of, step_typed_length_of,
};
use crate::staged::{Frame, op_kind, string_length};
use crate::words::{HOLE_A, Out, S, canonical, payload};

/// `DirectArray`: continues where the register at hole 1 holds a direct array.
#[inline(always)]
fn array_row(s: S) -> Out {
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let done = step_direct_array_of::<op_kind::kind_types::DirectArray_, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        LEFT,
    );
    finish(frame, done)
}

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

/// A typed array's `length` (`TypedLength`): the count the loop entry's words hold, an int32. The frame
/// reads the entry words at the site hole 1 names (`places_heap.rs`).
#[inline(always)]
fn typed_length_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let done = step_typed_length_of::<op_kind::kind_types::TypedLength_, _, _>(
        &mut bound_stage(&s, HOLE_A),
        &mut frame,
        DEST,
        LEFT,
    );
    finish(frame, done)
}

/// `ArrayLength`: the `length` of the direct array at hole 1, defined into the destination. A string's
/// length (`string_length::length_of`) is the fallback where the array operation does not hold.
#[inline(always)]
fn length_row<const D: u8>(s: S, payload: usize) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    if step_array_length_of::<op_kind::kind_types::ArrayLength_, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        DEST,
        LEFT,
    ) {
        return finish(frame, true);
    }
    let mut stage = StencilStage::with_payload(0, payload as u64);
    let base = frame.read(&mut stage, LEFT);
    deliver::<D>(
        frame.s,
        need!(
            frame.s,
            string_length::length_of(&mut stage, base, ())
        ),
    )
}

/// `ArrayAppend`: the Number operand (hole 1) appended to the array at hole 0 where its backing is writable and has room
/// (`Places::heap_array_append`, the staged `store_added` path); a hit continues at TAKEN.
#[inline(always)]
fn append_row<const A: u8>(s: S) -> Out {
    let mut frame = Places::new::<MEM, A, MEM>(s);
    let done = step_array_append_of::<op_kind::kind_types::ArrayAppend_, _, _>(
        &mut bound_stage(&s, ELEMENT_SITES),
        &mut frame,
        DEST,
        LEFT,
    );
    finish_fast(frame, done)
}

#[inline(always)]
pub(super) fn run<const KIND: u8, const ENTRY: bool, const D: u8, const A: u8, const B: u8>(
    s: S,
) -> Out {
    let payload = payload(&s);
    if const { KIND == ARRAY_ROW } {
        array_row(s)
    } else if const { KIND == LENGTH_ROW } {
        length_row::<D>(s, payload)
    } else if const { KIND == INDEX_ROW } {
        index_row::<ENTRY, D, B>(s, payload)
    } else if const { (TYPED_INDEX_ROW <= KIND && KIND <= TYPED_INDEX_LAST) } {
        typed_index_row::<KIND, ENTRY, D, B>(s, payload)
    } else if const { (TYPED_STORE_ROW <= KIND && KIND <= TYPED_STORE_LAST) } {
        typed_store_row::<KIND, ENTRY, A, B>(s, payload)
    } else if const { KIND == TYPED_LENGTH_ROW } {
        typed_length_row::<D>(s)
    } else if const { KIND == APPEND_ROW } {
        append_row::<A>(s)
    } else {
        store_row::<ENTRY, A, B>(s, payload)
    }
}
