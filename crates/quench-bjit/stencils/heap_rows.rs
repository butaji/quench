//! The heap rows: a captured value, a dense or typed array element read or replaced, an entry-record
//! field, an array proof. Each is the shared staged row (`staged/{environment,elements,entry,
//! value}.rs`) run on `StencilStage`, so the layout reads have one definition across the
//! interpreter, the specializers and the stencils.
//!
//! The inline-cache rows (`ic_rows.rs`) are dispatched from `run`; for them `ENTRY` is `CHAINED`.
//!
//! The `this` row, the plain local rows, the array proof, the array and typed-array lengths, the
//! dense element read and store and the array append are the staged `Operation`s the interpreter
//! decodes (`LoadThis`, `LoadLocalPlain`, `StoreLocalPlain`, `DirectArray`, `ArrayLength`,
//! `TypedLength`, `ElementRead`, `ElementWrite`, `ArrayAppend`), run over the row's places
//! (`places.rs`) with the frame answers of `places_heap.rs`. An entry element row (dense or typed)
//! runs the same `ElementRead` / `ElementWrite` through `places_view.rs`, whose view is the one the
//! loop's entry proved at the site its hole names; the entry-record field row reads that site too.
//!
//! Holes: 0 is the destination frame offset (the array's, for a store), 1 and 2 the operands'
//! (a field row's entry-record byte offset in 1); a capture's two per-site operands (the slot,
//! and the slot's byte offset) are holes 1 and 2. A site field read (`SITE_ROW`) packs the
//! object register's frame offset above the destination's in hole 0, takes the process's narrow
//! upper-word table as hole 1 and its cache entry's byte offset as hole 2. An array length read
//! (`LENGTH_ROW`, an array's or a string's) takes the destination in hole 0 and the base word's frame offset in hole 1. A
//! capture store (`CAPTURE_SET_ROW`) takes its value operand in hole 0 and the slot and its byte
//! offset in holes 1 and 2. A field store (`SITE_STORE_ROW`) takes the object register's frame
//! offset in hole 0, its value operand in hole 1 and the cache entry's byte offset in hole 2. A
//! chained site read (`ENTRY`) carries both entry offsets in hole 2. The rows of the activation's
//! receiver (`THIS_SITE_ROW`, `THIS_STORE_ROW`) take it from their window's header (`context_word`), so their hole 0 is the
//! destination alone (a read) or unused (a store).
//! The global object's slot rows (`GLOBAL_READ_ROW`, `GLOBAL_STORE_ROW`) take its record id in hole 1
//! (the store: hole 0) and the slot's byte offset in hole 2; a constant row takes its word in hole 1
//! and the realm proof (`REALM_ROW`) a VM field offset in hole 1 and the global object's word in hole 2.
//! Every failed proof leaves through exit 0 with nothing written, so the interpreter runs the
//! instruction.

// A store's strictness decides only the VM's refused store, which a row leaves to at its miss: the
// rows build their writes `strict: false`.
use crate::codes::{
    ADD_ARENA_ROW, ADD_EITHER_ROW, ADD_PACKED_ROW, APPEND_ROW, ARRAY_ROW, CALLEE_CAPTURE_ROW,
    CAPTURE_IDENTITY_ROW, CAPTURE_ROW, CAPTURE_SET_ROW, CHAR_CODE_AT_ROW, CONSTANT_ROW,
    DECLARED_ROW, EMPTY_ARRAY_ROW, EMPTY_OBJECT_ROW, ENV_DEFINE_ROW, ENV_ROW, ENV_SET_ROW,
    FIELD_ROW, FOR_IN_ROW, GLOBAL_READ_ROW, GLOBAL_STORE_ROW, HELD_LINK_AT, HELD_ROW,
    IC_GET_HOLDER_ROW, IC_GET_ROW, IC_KNOWN_GET_FLAT_ROW, IC_KNOWN_GET_ROW,
    IC_KNOWN_SET_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ROW,
    IC_KNOWN_SET_INT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ROW,
    IC_KNOWN_SET_INT_ROW, IC_KNOWN_SET_ROW, IC_PROOF_ROW, IC_SET_INT_ROW, IC_SET_ROW, IDENTITY_ROW,
    INDEX_ROW, INSTANCEOF_ROW, KEY_ROW, LAST_INT_PIN, LENGTH_ROW, LEXICAL_READ_ROW,
    LEXICAL_WRITE_ROW, LIVE_ROW, LOAD_CHECKED_ROW, LOAD_LOCAL_ROW, MEM, MEMINT, NAME_ARENA_ROW,
    NAME_EITHER_ROW, OBJECT_ROW, PARSE_INT_ROW, PIN, PINF, PROTOTYPE_ROW, REALM_ROW,
    SHAPE_FLAT_ROW, SHAPE_ROW, SITE_ROW, SITE_STORE_ROW, STAGED_FIRST, STAGED_LAST,
    STORE_CHECKED_ROW, STORE_LOCAL_ROW, STORES_ROW, THIS_ADD_ARENA_ROW, THIS_ADD_EITHER_ROW,
    THIS_ADD_PACKED_ROW, THIS_ROW, THIS_SITE_ROW, THIS_STORE_ROW, TYPED_INDEX_LAST,
    TYPED_INDEX_ROW, TYPED_LENGTH_ROW, TYPED_STORE_LAST, TYPED_STORE_ROW, TYPEOF_INDEX_ROW,
    TYPEOF_IS_ROW, TYPEOF_ISNOT_ROW, TYPEOF_STRING_ROW,
};
use crate::ic_rows;
use crate::layout::shared_words::{capture_len, capture_values};
use crate::layout::words::{DIRECT_ARRAY_TAG, DIRECT_OBJECT_TAG};
use crate::layout::{
    CONTEXT_BODY, JS_STEP_ARRAY_RECORD_BASE, JS_STEP_OBJECT_RECORD_BASE,
    JS_STEP_STORES_SPECIALIZED,
};
use crate::layout::{
    JS_STEP_ARRAY_CURSOR, JS_STEP_EMPTY_ARRAY_LAYOUT, JS_STEP_EMPTY_ARRAY_PAYLOAD,
    JS_STEP_EMPTY_OBJECT_LAYOUT, JS_STEP_EMPTY_OBJECT_PAYLOAD, JS_STEP_OBJECT_CURSOR,
    NATIVE_ARRAY_LAYOUT, NATIVE_OBJECT_LAYOUT, NATIVE_RECORD_CURSOR_LAYOUT,
};
use crate::numeric::{HOLE_A, HOLE_B, Out, S, deliver, index_of};
use crate::places::{DEST, LEFT, Places, RIGHT, finish, finish_fast};
use crate::places_view::{ELEMENT_SITES, PlacesView, entry_dense, entry_typed, typed_kind};
use crate::stage::bound_stage;
pub(crate) use crate::stage::stage_site;
use crate::staged::bump::Template;
use crate::staged::object::Form;
use crate::staged::stencil_rows::{
    step_capture_identity_of, step_char_code_at_of, step_empty_allocation_of, step_parse_int_of,
    step_array_append_of, step_array_length_of, step_direct_array_of, step_element_read_of,
    step_element_write_of, step_guard_declared_of, step_guard_identity_of, step_guard_prototype_of,
    step_guard_shape_of, step_guard_stores_of, step_load_checked_of, step_load_local_of,
    step_store_checked_of, step_store_local_of, step_this_of, step_typed_length_of,
};
use crate::staged::{Frame, Stage, Step, op_kind, string_length};
use crate::staged::{code_units, environment, parse_int};
use crate::words::{canonical, hole, hole64, hop, int_bits, string_bases};
pub(crate) use crate::words::{context_word, payload, set_context_word, word_at};
use crate::{environment_rows, key_rows, name_rows, site_rows, staged_rows};

mod element_rows;
mod families;
mod guard_rows;
mod value_rows;

use families::{Family, family};

/// `this` (`LoadThis`): the activation's receiver defined into the destination, where it holds one.
#[inline(always)]
fn this_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let done = step_this_of::<{ op_kind::LOAD_THIS }, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        DEST,
    );
    finish(frame, done)
}

/// A local slot read (`LoadLocalPlain`): the slot number is hole 1.
#[inline(always)]
fn load_local_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let done = step_load_local_of::<{ op_kind::LOAD_LOCAL_PLAIN }, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        DEST,
        hole::<HOLE_A>() as u16,
    );
    finish(frame, done)
}

/// A local slot write of the first operand (`StoreLocalPlain`): the slot number is hole 2. A hit continues at
/// TAKEN, as every row that has a helper step behind it does (`finish_fast`).
#[inline(always)]
fn store_local_row<const A: u8>(s: S) -> Out {
    let mut frame = Places::new::<MEM, A, MEM>(s);
    let done = step_store_local_of::<{ op_kind::STORE_LOCAL_PLAIN }, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        LEFT,
        hole::<HOLE_B>() as u16,
    );
    finish_fast(frame, done)
}

/// A fast arm's local slot read that leaves into the helper step for a binding in its temporal dead zone:
/// the slot number is hole 1 (`LoadLocalChecked`, not numeric).
#[inline(always)]
fn load_checked_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let done = step_load_checked_of::<{ op_kind::LOAD_LOCAL_CHECKED }, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        DEST,
        hole::<HOLE_A>() as u16,
    );
    finish_fast(frame, done)
}

/// A fast arm's local slot write of the first operand to an initialized binding: the slot number is
/// hole 2 (`StoreLocalChecked`, not initializing, no result).
#[inline(always)]
fn store_checked_row<const A: u8>(s: S) -> Out {
    let mut frame = Places::new::<MEM, A, MEM>(s);
    let done = step_store_checked_of::<{ op_kind::STORE_LOCAL_CHECKED }, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        LEFT,
        hole::<HOLE_B>() as u16,
    );
    finish_fast(frame, done)
}

/// The register at frame offset hole 1 holds exactly the word of hole 2 (`guard::identity`).
#[inline(always)]
fn identity_row(s: S) -> Out {
    let source = word_at(s.frame, hole::<HOLE_A>());
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let held = step_guard_identity_of::<{ op_kind::GUARD_IDENTITY }, _, _>(
        &mut bound_stage(&s, 0),
        &mut frame,
        source,
        hole64::<HOLE_B>(),
    );
    finish(frame, held)
}

#[inline(always)]
fn register_row<const KIND: u8, const D: u8, const A: u8>(s: S) -> Out {
    match KIND {
        IDENTITY_ROW => identity_row(s),
        THIS_ROW => this_row::<D>(s),
        LOAD_LOCAL_ROW => load_local_row::<D>(s),
        STORE_LOCAL_ROW => store_local_row::<A>(s),
        LOAD_CHECKED_ROW => load_checked_row::<D>(s),
        _ => store_checked_row::<A>(s),
    }
}

/// A match on a constant enum can still instantiate every arm in rustc's discovery IR.
/// Check exhaustiveness once, then give monomorphization a constant boolean per arm so
/// an edit in one family only invalidates shards that actually use it.
macro_rules! dispatch_family {
    ($kind:expr, $($variant:path => $row:expr,)+) => {{
        const { match family($kind) { $($variant => (),)+ } }
        $(if const { matches!(family($kind), $variant) } {
            return $row;
        })+
        unreachable!()
    }};
}

/// Runs the row of kind `KIND` in its family's module, over the places its holes name.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const ENTRY: bool, const D: u8, const A: u8, const B: u8>(
    s: S,
) -> Out {
    let payload = payload(&s);
    dispatch_family! { KIND,
        Family::Staged => hop(staged_rows::run::<KIND, D, A, B>(s)),
        Family::Environment => environment_rows::run::<KIND, ENTRY, D, A>(s, payload),
        Family::Site => site_rows::run::<KIND, ENTRY, D, A>(s, payload),
        Family::Key => key_rows::run::<KIND>(s, payload),
        Family::Name => name_rows::run::<KIND, ENTRY, A>(s, payload),
        Family::Register => register_row::<KIND, D, A>(s),
        Family::Ic => ic_rows::run::<KIND, ENTRY, D, A>(s),
        Family::Guard => guard_rows::run::<KIND>(s),
        Family::Heap => value_rows::run::<KIND, D, B>(s, payload),
        Family::Element => element_rows::run::<KIND, ENTRY, D, A, B>(s, payload),
    }
}

