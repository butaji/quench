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

/// One add of a run of adds: the value it stores, and the shape the owner holds once it is in.
#[derive(Clone, Copy)]
pub(crate) struct AddStep {
    pub(crate) value: Value,
    pub(crate) shape: ShapeId,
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
    if vector.has_inline_property_storage()
        && slot < INLINE_PROPERTY_COUNT
        && data.store_inline_narrow(extras, elements, slot, &class_of(value.to_bits()))
    {
        data.set_shape(shape, properties, extras);
        return;
    }
    append_properties_cold(data, properties, extras, elements, vector, slot, &[AddStep { value, shape }], want);
}

/// `append_property` of the run `steps` at `slot..`: each value lands in the owner's storage
/// as its own add would put it, and the owner publishes only the run's last shape, once (one
/// storage move, one departure, one layout). `referents` as `stored_referents` gives them.
pub(super) fn append_properties(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    steps: &[AddStep],
    want: usize,
    referents: &[Referent],
) {
    let Some(last) = steps.last() else {
        return;
    };
    for (index, step) in steps.iter().enumerate() {
        let referent = crate::value_vec::referent_at(referents, index);
        properties.note_shape_value(step.shape, slot + index, step.value, referent);
    }
    let vector = data.properties(extras);
    let mut stored = 0;
    if vector.has_inline_property_storage() {
        while stored < steps.len()
            && slot + stored < INLINE_PROPERTY_COUNT
            && data.store_inline_narrow(extras, elements, slot + stored, &class_of(steps[stored].value.to_bits()))
        {
            stored += 1;
        }
    }
    if stored == steps.len() {
        return data.set_shape(last.shape, properties, extras);
    }
    let vector = data.properties(extras);
    append_properties_cold(data, properties, extras, elements, vector, slot + stored, &steps[stored..], want);
}

/// Grow privately, then publish just the final descriptor. A narrow run can
/// both widen and move on one add. No intermediate layout has readers.
#[cold]
#[inline(never)]
fn append_properties_cold(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    previous: ValueVec,
    slot: usize,
    steps: &[AddStep],
    want: usize,
) {
    let shape = steps[steps.len() - 1].shape;
    let next = if previous.has_inline_property_storage() {
        let inline = data.inline_properties(extras).expect("inline storage");
        let mut values = smallvec::SmallVec::<[Value; INLINE_PROPERTY_COUNT + 1]>::from_slice(&inline[..slot]);
        values.extend(steps.iter().map(|step| step.value));
        let mut moved = properties.with_values(shape, &values);
        moved.preserve_integrity_from(previous);
        moved
    } else {
        let mut run = if previous.is_narrow() { properties.widen(previous) } else { previous };
        for step in steps {
            properties.push(&mut run, step.value, want);
            run.set_shape(step.shape);
        }
        let mut unmoved = run;
        unmoved.set_shape(previous.shape());
        if unmoved.into_parts() == previous.into_parts() {
            return data.set_shape(shape, properties, extras);
        }
        run
    };
    data.publish_moved_add(next, properties, extras, elements);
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
