//! Property stores and young owner runs, as free functions over one object's storage.

use quench_edge::class_of;
use super::property_writes::direct_referent;
use super::*;
use crate::staged::{Arenas, Concrete};
use crate::typed_ir::Referent;
use quench_edge::ShapeId;

/// Bits per radix pass when ordering property owners by arena offset. Each
/// pass counts into a table of `2^bits` buckets, which every compacting
/// collection allocates; a byte keeps it small.
#[cfg(test)]
pub(super) const OFFSET_RADIX_BITS: u32 = u8::BITS;
/// An owner key keeps the arena offset in the high half and the slot index in the low half.
pub(super) const OWNER_KEY_HALF_BITS: u32 = u32::BITS;
/// Radix passes that order the whole offset half.
#[cfg(test)]
pub(super) const OFFSET_RADIX_PASSES: u32 = OWNER_KEY_HALF_BITS / OFFSET_RADIX_BITS;

#[inline]
pub(super) fn pack_offset_owner(offset: usize, owner: usize) -> u64 {
    debug_assert!(offset <= u32::MAX as usize && owner <= u32::MAX as usize);
    ((offset as u64) << OWNER_KEY_HALF_BITS) | owner as u64
}

#[inline]
pub(super) fn owner_of_packed(key: u64) -> usize {
    (key & u64::from(u32::MAX)) as usize
}

/// Lists a young survivor's run for `Heap::evacuate_young_runs`, out of line: survivors are
/// few, and the sweep's visitor stays small enough to inline.
#[inline(never)]
pub(super) fn note_young_owner(
    owners: &mut Vec<(usize, YoungOwner)>,
    start: usize,
    owner: YoungOwner,
) {
    owners.push((start, owner));
}

/// The record that owns a young run (`ValueArena::young_run_padded`): a direct object, or a
/// function, whose own properties a recorded closure allocates finished.
#[derive(Clone, Copy)]
pub(super) enum YoungOwner {
    Object(RecordId),
    Function(RecordId),
}

/// `Heap::property_add` on the owner's storage: writes `value` at `slot`, the owner's
/// storage length, and moves the owner to `shape`. `want` is the capacity a moved arena run
/// takes (`ValueArena::push`), zero for the next class.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn append_property(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    value: Value,
    shape: ShapeId,
    want: usize,
    referent: Referent,
) {
    properties.note_shape_value(shape, slot, value, referent);
    let vector = data.properties(extras);
    if vector.is_narrow() || !vector.has_inline_property_storage() || slot >= INLINE_PROPERTY_COUNT {
        return append_property_cold(data, properties, extras, elements, slot, value, shape, want);
    }
    if !data.store_inline_narrow(extras, elements, slot, &class_of(value.to_bits())) {
        return widen_inline_then_shape(data, properties, extras, elements, shape, slot, value);
    }
    data.set_shape(shape, properties, extras);
}

/// The add that `append_property` does not take inline: a narrow run is widened first, then the
/// value goes to out-of-line storage, the inline values, or the outgrown inline storage.
#[cold]
#[inline(never)]
fn append_property_cold(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    value: Value,
    shape: ShapeId,
    want: usize,
) {
    let mut vector = data.properties(extras);
    if vector.is_narrow() {
        // An add grows the run, which only a wide run does (`ValueArena::push`).
        vector = properties.widen(vector);
        data.set_properties(vector, properties, extras, elements);
    }
    if !vector.has_inline_property_storage() {
        append_out_of_line(data, properties, extras, elements, vector, value, want);
    } else if slot < INLINE_PROPERTY_COUNT {
        if !data.store_inline_narrow(extras, elements, slot, &class_of(value.to_bits())) {
            widen_inline_storage(data, properties, extras, elements, shape, slot + 1, slot, value);
        }
    } else {
        outgrow_inline_storage(data, properties, extras, elements, slot, shape, value);
    }
    data.set_shape(shape, properties, extras);
}

/// The inline store refused a value a narrow slot cannot hold: the inline values widen, then the
/// shape is recorded.
#[cold]
#[inline(never)]
fn widen_inline_then_shape(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    shape: ShapeId,
    slot: usize,
    value: Value,
) {
    widen_inline_storage(data, properties, extras, elements, shape, slot + 1, slot, value);
    data.set_shape(shape, properties, extras);
}

/// The append to storage that lives out of line: the run takes `value`, and the owner's storage
/// is rewritten only if the run moved or grew. `set_shape` in `append_property` records the shape.
#[cold]
#[inline(never)]
fn append_out_of_line(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    mut vector: ValueVec,
    value: Value,
    want: usize,
) {
    let before = vector.into_parts();
    properties.push(&mut vector, value, want);
    // An append within its range leaves the storage as it was.
    if vector.into_parts() != before {
        data.set_properties(vector, properties, extras, elements);
    }
}

/// The add that outgrows the inline values (`append_property` at `INLINE_PROPERTY_COUNT`): one
/// arena range sized for the grown shape, not one for the inline values that the add then
/// outgrows at once.
pub(super) fn outgrow_inline_storage(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    shape: ShapeId,
    value: Value,
) {
    debug_assert_eq!(slot, INLINE_PROPERTY_COUNT);
    let inline = data.inline_properties(extras).expect("inline storage");
    let mut grown = [value; INLINE_PROPERTY_COUNT + 1];
    grown[..INLINE_PROPERTY_COUNT].copy_from_slice(&inline);
    let moved = properties.with_values(shape, &grown);
    data.replace_property_storage(
        moved,
        [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
        properties,
        extras,
        elements,
    );
}

/// Join an initialized object's contents at publication or a new live-heap census.
/// Dictionary properties do not participate in shape-owned slot observations.
pub(super) fn join_object_slot_values(
    object: &Object,
    properties: &mut ValueArena,
    records: &ObjectRecordSpace,
    stage: Concrete<Arenas>,
) {
    let shape = object.exact_shape();
    if shape != object.shape() {
        return;
    }
    for slot in 0..properties.shape_length(shape) {
        // SAFETY: the initialized object's exact, non-dictionary shape holds the slot.
        let value = unsafe { read_exact_slot(object, stage, slot) };
        properties.note_shape_value(shape, slot, value, direct_referent(records, value));
    }
}

/// Reads a live slot outside dictionary storage, shared by execution and type admission.
///
/// # Safety
/// The slot exists and the object is not in dictionary storage.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn read_exact_slot(object: &Object, stage: Concrete<Arenas>, slot: usize) -> Value {
    // SAFETY: the caller proves the exact slot exists; the stage's arenas hold the object.
    unsafe { crate::staged::concrete_own_read(object, stage, slot) }
}

/// Whether a store that `widened` its slot's owner is left to the caller: a native-preserving
/// store declines it.
#[inline]
pub(super) fn declines_widening(widened: bool, layout: PropertyStoreLayout) -> bool {
    widened && layout == PropertyStoreLayout::PreserveNative
}

/// Stores `value` at `slot` of `data`, whose exact shape outside dictionary storage holds it:
/// arena values without extras need no other decoding (as `property_get_flat`), and inline
/// values that cannot take `value` move to the arena only under MayWiden.
/// Preserve declines before changing storage or values.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn store_exact_slot(
    stage: Concrete<Arenas>,
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    value: Value,
    layout: PropertyStoreLayout,
    referent: Referent,
) -> bool {
    // The caller matched the exact shape, which holds the slot outside dictionary storage.
    // SAFETY: the caller matched the exact shape, which holds the slot.
    let widened = unsafe { properties.note_exact_slot_word(data.shape(), slot, value, referent) };
    if declines_widening(widened, layout) {
        return false;
    }
    // Code that held the object's values as constants retires before the write
    // (`Object::note_constant_write`); the exact shape a cache records leaves the mark out.
    data.note_constant_write();
    // A plain arena run first, by one payload compare (`Object::plain_arena_start`): the
    // extras-tag and flag tests of `exact_storage` were six instructions per store.
    if let Some(start) = data.plain_arena_start() {
        debug_assert!(matches!(data.exact_storage(), ExactStorage::Plain(plain) if plain == start));
        // SAFETY: as below.
        unsafe { properties.set_flat_at(start, slot, value) };
        return true;
    }
    store_by_storage(stage, data, properties, extras, elements, slot, value, layout)
}

/// `store_exact_slot`'s store by the object's storage form, once the plain arena run is ruled
/// out: false where `layout` declines a store that would widen.
pub(super) fn store_by_storage(
    stage: Concrete<Arenas>,
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    value: Value,
    layout: PropertyStoreLayout,
) -> bool {
    match data.exact_storage() {
        // SAFETY: as above.
        ExactStorage::Plain(start) => unsafe { properties.set_flat_at(start, slot, value) },
        // An object without extras was never a prototype: its store moves no epoch.
        ExactStorage::PackedInline => {
            if !store_packed_inline(data, properties, extras, elements, slot, value, layout) {
                return false;
            }
        }
        // A prototype's store of the value it holds changes nothing its readers took. SAFETY: as above.
        ExactStorage::Extended { .. }
            if data.was_used_as_prototype(extras)
                && unsafe { read_exact_slot(data, stage, slot) } == value => {}
        ExactStorage::Extended { inline } => {
            data.note_value_write(extras, slot);
            // SAFETY: as above.
            unsafe { store_extended_slot(data, properties, extras, slot, value, inline) };
        }
        ExactStorage::Narrow => {
            if !store_narrow_run(data, properties, extras, elements, slot, value, layout) {
                return false;
            }
        }
    }
    true
}

/// The store into packed inline storage: the value's narrow form in place, else the storage
/// widens when `layout` allows it; false where it declines.
pub(super) fn store_packed_inline(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    value: Value,
    layout: PropertyStoreLayout,
) -> bool {
    if data.store_packed_narrow(slot, value.to_narrow()) {
        return true;
    }
    if layout != PropertyStoreLayout::MayWiden {
        return false;
    }
    let length = properties.len(data.properties(extras));
    let shape = data.shape();
    widen_inline_storage(data, properties, extras, elements, shape, length, slot, value);
    true
}

/// `store_exact_slot` of an `Extended` object, without the prototype epoch: into the inline
/// values its extras hold, or its arena run.
///
/// # Safety
/// As `store_exact_slot`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn store_extended_slot(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    slot: usize,
    value: Value,
    inline: bool,
) {
    if inline {
        data.store_extended_inline(extras, slot, value);
    } else {
        // SAFETY: the caller proves that the property slot exists outside dictionary storage.
        unsafe { properties.set_flat_unchecked(data.properties(extras), slot, value) };
    }
}
