//! The inline-cache reads through `Concrete` (the interpreter's `GetField` and call-site hits, and the
//! heap's stores): the entry points the VM and the heap call, each the proved read a stencil runs too.

use super::super::object::proved_own_layout;
use super::super::{Concrete, Shaped, entry};
use super::*;

/// The own field a site's hint proved: the value at `slot` of `object` where its exact shape
/// is `shape`, else `None` (the interpreter's `GetField` hit: `GuardShape` then `LoadSlot`, the
/// ops `run` interprets, through `Concrete`), through the arena whose values start at `property_values`.
///
/// # Safety
/// `object` is a live record, and `property_values` is the base of the arena that holds its
/// run; a hint's slot is one its shape covers.
#[inline(always)]
pub unsafe fn concrete_own_field_hit(
    object: &crate::heap::Object,
    property_values: *const crate::Value,
    shape: u32,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(property_values);
    let record = object as *const crate::heap::Object as u64;
    own_field(&mut stage, record, shape, slot, ()).map(crate::value_vec::decode_staged_word)
}

/// `concrete_own_field_hit` of the global object, whose values the native tiers' planning moves behind
/// extras (`global_values_table`): the exact word's flat run on one compare, as there, and the extras'
/// run on a second (`proved_own_layout`) instead of the formed walk of `own_field_miss`, which
/// any other word still takes.
/// # Safety
/// As for `concrete_own_field_hit`.
#[inline(always)]
pub unsafe fn concrete_global_field_hit(
    object: &crate::heap::Object,
    property_values: *const crate::Value,
    shape: u32,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(property_values);
    let record = object as *const crate::heap::Object as u64;
    let word = auxiliary_word(&mut stage, record);
    // Each arm's form is a constant, so its layout tests no bit.
    let layout = if word == u64::from(shape) {
        proved_own_layout(
            &mut stage,
            Shaped::of_guard(record),
            0,
            usize::from(slot) + 1,
        )
    } else if word == u64::from(shape | OBJECT.extras_form) {
        proved_own_layout(
            &mut stage,
            Shaped::of_guard(record),
            OBJECT.extras_form,
            usize::from(slot) + 1,
        )
    } else {
        return unsafe { global_field_fallback(object, property_values, shape, slot) };
    }?;
    Some(crate::value_vec::decode_staged_word(read_slot(
        &mut stage,
        layout,
        slot,
        Representation::Tagged,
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
    property_values: *const crate::Value,
    shape: u32,
    slot: u16,
) -> Option<crate::Value> {
    unsafe { concrete_own_field_hit(object, property_values, shape, slot) }
}

/// The word at `slot` of the record `hint` names: the layout `hint` proves at `word` (`guard_layout`), read in the
/// storage form `form` (`HINTED_FORM`: the hint's own bits).
#[inline(always)]
fn hinted_slot_word<S: Stage>(
    stage: &mut S,
    record: S::Word,
    word: S::Word,
    hint: u32,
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
        &Reached {
            formed: Some(bits),
            shaped: Some(shaped),
            ..at
        },
        form_of_layout(hint),
        usize::from(slot) + 1,
        miss,
    )?;
    Some(read_slot(stage, layout, slot, Representation::Tagged))
}

/// `concrete_own_field_hit` through a lane record's own-field hint, whose `hint` is a layout
/// id (`Object::hint_shape`): one compare of the record's own word proves the exact shape and
/// the storage form, which the id's entry then tells.
///
/// A fixed `FORM` is the form of every hint a record of it holds: its handler is chosen from
/// the hint it is installed with (`own_formed_handler`), and a later hint either re-chooses it
/// or names no object's layout (a cleared hint), so equality proves `FORM` too.
///
/// # Safety
/// As for `concrete_own_field_hit`; for a fixed `FORM`, a hint some object's layout equals
/// names `FORM`.
#[inline(always)]
pub unsafe fn concrete_hinted_own_field_hit<const FORM: u32>(
    object: &crate::heap::Object,
    property_values: *const crate::Value,
    hint: u32,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(property_values);
    let record = object as *const crate::heap::Object as u64;
    let word = layout_id(&mut stage, record);
    // A fixed form's hint names it (the caller's contract), so equality proves that form
    // and its layout is read without testing the bits; no narrow run's layout matches it.
    let tagged = FORM != HINTED_FORM && FORM & TAGGED_SLOTS != 0;
    let form = if FORM == HINTED_FORM {
        FORM
    } else {
        FORM & !TAGGED_SLOTS
    };
    // The same row a specializer runs (`IcOp::GuardLayout`, then the proved form's layout):
    // one compare proves shape and form, and the layout tests no form bit.
    let word = hinted_slot_word(&mut stage, record, word, hint, slot, form, ())?;
    // Packed and narrow slots hold narrow values, never a raw double (`packed_read`,
    // `narrow_read`), so a fixed one of those forms skips the float-slot decode.
    if tagged || form == OBJECT.inline_form || form == OBJECT.narrow_form {
        return Some(crate::Value::from_bits(word));
    }
    Some(crate::value_vec::decode_staged_word(word))
}

/// The own data value the field cache entry of the site `offset` bytes into `entries` (the
/// running program's table, `Vm::active_field_entries`) names in `object`, which the object
/// record table at `records` holds: the interpreter's primary read of a site, `site_own_read`
/// through `Concrete`, the own arm of the row the stencil build compiles from `site_read`. `None`
/// where it misses, or the entry names a prototype holder.
///
/// # Safety
/// `entries` is the table of the running program and `offset` a site's byte offset in it,
/// `records` the object record reservation and `property_values` the base of the arena that
/// holds the record's run; none outlives the call.
#[inline(always)]
pub unsafe fn concrete_site_own_read(
    property_values: *const crate::Value,
    (entries, records): (u64, u64),
    object: crate::Value,
    offset: u64,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(property_values);
    entry::site_own_read(&mut stage, (entries, records), object.to_bits(), offset, ())
        .map(crate::value_vec::decode_staged_word)
}

/// `site_read` through `Concrete`: own and prototype-held entries alike.
///
/// # Safety
/// As `concrete_site_own_read`.
#[cfg(test)]
pub(crate) unsafe fn concrete_site_read(
    property_values: *const crate::Value,
    (entries, records): (u64, u64),
    object: crate::Value,
    offset: u64,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(property_values);
    entry::site_read(
        &mut stage,
        (entries, records, 0),
        object.to_bits(),
        offset,
        (),
    )
    .map(crate::value_vec::decode_staged_word)
}

/// The value `object.first.second` reads through the field cache entries `first` and `second`
/// (byte offsets into `entries`): `site_own_chain` through `Concrete`, one proof of the tables for
/// both reads. `None` where either misses.
///
/// # Safety
/// As `concrete_site_own_read`, for both offsets.
#[inline(always)]
pub unsafe fn concrete_site_own_chain(
    property_values: *const crate::Value,
    tables: (u64, u64),
    object: crate::Value,
    offsets: (u64, u64),
) -> Option<crate::Value> {
    let mut stage = Concrete::new(property_values);
    entry::site_own_chain(&mut stage, tables, object.to_bits(), offsets, ())
        .map(crate::value_vec::decode_staged_word)
}

/// The store of `value` into the own data field the site's entry `offset` bytes into `entries`
/// names in `object`: `site_store` through `Concrete` over `heap`, which admits it where the
/// write barrier needs no log. False changes nothing.
///
/// # Safety
/// As `concrete_site_read`, with `heap` the heap whose tables `entries` and `records` are.
#[inline(always)]
#[cfg(not(stencil_build))]
pub unsafe fn concrete_site_store(
    heap: &crate::heap::Heap,
    (entries, records): (u64, u64),
    object: crate::Value,
    offset: u64,
    value: crate::Value,
) -> bool {
    let mut stage = Concrete::storing(heap);
    entry::site_store(
        &mut stage,
        (entries, records),
        object.to_bits(),
        offset,
        (value.to_bits(), true, None),
        (),
    )
    .is_some()
}
