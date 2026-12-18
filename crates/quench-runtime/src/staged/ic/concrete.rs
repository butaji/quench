//! The inline-cache reads through `Concrete` (the interpreter's `GetField` and call-site hits, and the
//! heap's stores): the entry points the VM and the heap call, each the proved read a stencil runs too.

use quench_edge::{LayoutId, ShapeId};

use super::super::object::proved_own_layout;
use super::super::{Concrete, Shaped, entry};
use super::*;
use crate::staged::ArenaStage;

/// The own field a site's hint proved: the value at `slot` of `object` where its exact shape
/// is `shape`, else `None` (the interpreter's `GetField` hit: `GuardShape` then `LoadSlot`, the
/// ops `run` interprets, through `Concrete`), through the property tables of the owning heap.
///
/// # Safety
/// `object` is a live record, and `heap` is the heap that holds its
/// run; a hint's slot is one its shape covers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_own_field_hit(
    object: &crate::heap::Object,
    heap: &crate::heap::Heap,
    shape: ShapeId,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::reading(heap);
    let record = object as *const crate::heap::Object as u64;
    let word = auxiliary_word(&mut stage, record)
        & !u64::from(crate::staged::object_encoding::CONSTANT_FORM);
    let at = Reached {
        auxiliary: Some(word),
        ..Reached::bare(record)
    };
    let (_, layout) = guard_either_layout(&mut stage, &at, shape, usize::from(slot) + 1, ())?;
    Some(crate::Value::from_bits(read_slot(
        &mut stage,
        layout,
        slot,
        Rep::Tagged,
    )))
}

/// `concrete_own_field_hit` of the global object, whose values the native tiers' planning moves behind
/// extras (`global_values_table`): the exact word's flat run on one compare, as there, and the extras'
/// run on a second (`proved_own_layout`) instead of the formed walk of `own_field_miss`, which
/// any other word still takes.
/// # Safety
/// As for `concrete_own_field_hit`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_global_field_hit(
    object: &crate::heap::Object,
    heap: &crate::heap::Heap,
    shape: ShapeId,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::reading(heap);
    let record = object as *const crate::heap::Object as u64;
    let word = auxiliary_word(&mut stage, record)
        & !u64::from(crate::staged::object_encoding::CONSTANT_FORM);
    let shaped = Shaped::of_guard(record);
    // Each arm's form is a constant, so its layout tests no bit.
    let layout = if word == u64::from(shape.raw()) {
        proved_own_layout(&mut stage, shaped, 0, usize::from(slot) + 1)
    } else if word == u64::from(shape.raw() | OBJECT.extras_form) {
        proved_own_layout(
            &mut stage,
            shaped,
            OBJECT.extras_form,
            usize::from(slot) + 1,
        )
    } else {
        return unsafe { global_field_fallback(object, heap, shape, slot) };
    }?;
    Some(crate::Value::from_bits(read_slot(
        &mut stage,
        layout,
        slot,
        Rep::Tagged,
    )))
}

/// `concrete_own_field_hit` for a global object whose exact word is neither flat form: the general
/// hit's formed walk.
/// # Safety
/// As for `concrete_own_field_hit`.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
unsafe fn global_field_fallback(
    object: &crate::heap::Object,
    heap: &crate::heap::Heap,
    shape: ShapeId,
    slot: u16,
) -> Option<crate::Value> {
    unsafe { concrete_own_field_hit(object, heap, shape, slot) }
}

/// The word at `slot` of the record `hint` names: the layout `hint` proves at `word` (`guard_layout`), read in the
/// storage form `form` (`HINTED_FORM`: the hint's own bits).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn hinted_slot_word<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    word: S::Word,
    hint: LayoutId,
    slot: u16,
    form: u32,
    miss: S::Miss,
) -> Option<S::Word> {
    let at = Reached {
        word: Some(word),
        ..Reached::bare(record)
    };
    let shaped = guard_layout(stage, &at, hint, miss)?;
    debug_assert!(
        form == HINTED_FORM || layout_form(hint) == form,
        "a fixed form's matched hint names it"
    );
    let bits = if form == HINTED_FORM {
        layout_form(hint)
    } else {
        form
    };
    let layout = slot_layout(
        stage,
        at.formed_receiver(shaped, bits),
        form_of_bits(bits),
        usize::from(slot) + 1,
        miss,
    )?;
    Some(read_slot(stage, layout, slot, Rep::Tagged))
}

/// `concrete_own_field_hit` through a lane record's own-field hint, whose `hint` is a layout
/// id (`Object::hint_layout`): one compare of the record's own word proves the exact shape and
/// the storage form, which the id's entry then tells.
///
/// A fixed `FORM` is the form of every hint a record of it holds: its handler is chosen from
/// the hint it is installed with (`own_formed_handler`), and a later hint either re-chooses it
/// or names no object's layout (a cleared hint), so equality proves `FORM` too.
///
/// # Safety
/// As for `concrete_own_field_hit`; for a fixed `FORM`, a hint some object's layout equals
/// names `FORM`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_hinted_own_field_hit<const FORM: u32>(
    object: &crate::heap::Object,
    heap: &crate::heap::Heap,
    hint: LayoutId,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::reading(heap);
    let record = object as *const crate::heap::Object as u64;
    let word = layout_id(&mut stage, record);
    // A fixed form's hint names it (the caller's contract), so equality proves that form
    // and its layout is read without testing the bits; no narrow run's layout matches it.
    let form = if FORM == HINTED_FORM {
        FORM
    } else {
        FORM & !TAGGED_SLOTS
    };
    // The same row a specializer runs (`IcOp::GuardLayout`, then the proved form's layout):
    // one compare proves shape and form, and the layout tests no form bit.
    let word = hinted_slot_word(&mut stage, record, word, hint, slot, form, ())?;
    Some(crate::Value::from_bits(word))
}

/// The own data value the field cache entry of the site `offset` bytes into `entries` (the
/// running program's table, `Vm::active_field_entries`) names in `object`, which the object
/// object record table holds: the interpreter's primary read of a site, `site_own_read`
/// through `Concrete`, the own arm of the row the stencil build compiles from `site_read`. `None`
/// where it misses, or the entry names a prototype holder.
///
/// # Safety
/// `entries` is the table of the running program and `offset` a site's byte offset in it, and
/// `heap` the heap that holds the record's run; none outlives the call.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_site_own_read(
    heap: &crate::heap::Heap,
    entries: u64,
    object: crate::Value,
    offset: u64,
) -> Option<crate::Value> {
    let mut stage = Concrete::reading(heap);
    entry::site_own_read(&mut stage, entries, object.to_bits(), offset, ())
        .map(crate::Value::from_bits)
}

/// `site_read` through `Concrete`: own and prototype-held entries alike.
///
/// # Safety
/// As `concrete_site_own_read`.
#[cfg(not(stencil_build))]
pub unsafe fn concrete_site_read(
    heap: &crate::heap::Heap,
    entries: u64,
    object: crate::Value,
    offset: u64,
) -> Option<crate::Value> {
    let mut stage = Concrete::reading(heap);
    entry::site_read(&mut stage, (entries, 0), object.to_bits(), offset, ())
        .map(crate::Value::from_bits)
}

/// The value `object.first.second` reads through the field cache entries `first` and `second`
/// (byte offsets into `entries`): `site_own_chain` through `Concrete`, one proof of the tables for
/// both reads. `None` where either misses.
///
/// # Safety
/// As `concrete_site_own_read`, for both offsets.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_site_own_chain(
    heap: &crate::heap::Heap,
    entries: u64,
    object: crate::Value,
    offsets: (u64, u64),
) -> Option<crate::Value> {
    let mut stage = Concrete::reading(heap);
    entry::site_own_chain(&mut stage, entries, object.to_bits(), offsets, ())
        .map(crate::Value::from_bits)
}

/// The store of `value` into the own data field the site's entry `offset` bytes into `entries`
/// names in `object`: `site_store` through `Concrete` over `heap`, which admits it where the
/// write barrier needs no log. False changes nothing.
///
/// # Safety
/// As `concrete_site_read`, with `heap` the heap whose table `entries` is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(not(stencil_build))]
pub unsafe fn concrete_site_store(
    heap: &crate::heap::Heap,
    entries: u64,
    object: crate::Value,
    offset: u64,
    value: crate::Value,
) -> bool {
    let mut stage = Concrete::storing(heap);
    entry::site_store(
        &mut stage,
        entries,
        object.to_bits(),
        offset,
        (value.to_bits(), true, None),
        (),
    )
    .is_some()
}
