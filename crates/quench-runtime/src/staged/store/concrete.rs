//! The interpreter's own-store paths (`Concrete`): the hinted and unhinted stores of an
//! object record's own field, which the stencil build does not compile.

use super::super::slot_store::gate_open;
use super::*;
use quench_edge::class_of;

/// The interpreter's reading of `own_store`: `value` stored at `slot` of object record
/// `record_id` of `heap` where its shape or layout matches `guard`. A result of false changes nothing.
///
/// # Safety
/// `record_id` names a live object record of `heap`, whose shape's slot the hint covers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn concrete_own_store(
    heap: &mut crate::heap::Heap,
    record_id: u32,
    guard: StoreGuard,
    slot: u16,
    value: crate::Value,
) -> bool {
    // SAFETY: the caller's contract; the gate reads the heap before any write.
    let record = unsafe { heap.unlogged_object_record(record_id) };
    let shape = match guard {
        StoreGuard::Shape(shape) => shape,
        // SAFETY: a live record, read before any write.
        StoreGuard::Layout(layout) => {
            return unsafe { hinted_own_store(heap, record, record_id, layout, slot, value) };
        }
    };
    // The common form first, as `own_store` takes it: a plain object's arena run, whose start
    // is the payload itself, after the same store gate. An exact shape equals the record's
    // word in the arena form alone, so one compare proves the shape and the form
    // (`Object::formed_plain_start`). Packed inline values and every miss take the staged
    // store, which changes nothing on a miss.
    // SAFETY: a live record, read before any write.
    if let Some(start) = unsafe { (*record).formed_plain_start(shape) } {
        // SAFETY: the shape matched, so its run holds `slot`.
        return unsafe { arena_own_store(heap, record_id, start, slot, value) };
    }
    staged_own_store(heap, record, record_id, shape, slot, value)
}

/// `concrete_own_store` of a record whose shape is not proved: the staged `own_store`, unhinted.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn staged_own_store(
    heap: &mut crate::heap::Heap,
    record: *mut crate::heap::Object,
    record_id: u32,
    shape: ShapeId,
    slot: u16,
    value: crate::Value,
) -> bool {
    let record = record as u64;
    let class = class_of(value.to_bits());
    let fact = recorded_fact(heap, shape, slot, &class);
    let mut stage = super::super::Concrete::storing(heap);
    own_store(
        &mut stage,
        record,
        u64::from(record_id),
        StoreGuard::Shape(shape),
        slot,
        (value.to_bits(), fact),
        (),
    )
    .is_some()
}

/// `concrete_own_store` of a hinted store. A hinted store's layout id (`Object::hint_layout`)
/// names the shape and the form: one compare of the record's own word, then the form the id's
/// entry tells picks the arm, as `own_store` does for a hint, without its second compare.
///
/// # Safety
/// `record` is the live object record of `record_id` (`unlogged_object_record`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn hinted_own_store(
    heap: &mut crate::heap::Heap,
    record: *mut crate::heap::Object,
    record_id: u32,
    layout: LayoutId,
    slot: u16,
    value: crate::Value,
) -> bool {
    // SAFETY: a live record, read before any write.
    if unsafe { (*record).layout_id() } != layout {
        return false;
    }
    let form = super::super::ic::layout_form(layout);
    if form == OBJECT.inline_form {
        return packed_own_store(heap, record, record_id, super::super::ic::layout_shape(layout), slot, value);
    }
    // SAFETY: as above; the record is still the layout's.
    unsafe { hinted_form_store(heap, record, record_id, layout, form, slot, value) }
}

/// `hinted_form_store` of a layout whose values sit behind extras: the staged hinted store
/// addresses the run the extras hold.
#[cfg_attr(stencil_build, inline(always))]
fn extras_form_store(
    heap: &mut crate::heap::Heap,
    record: *mut crate::heap::Object,
    record_id: u32,
    layout: LayoutId,
    slot: u16,
    value: crate::Value,
) -> bool {
    let fact = recorded_fact(
        heap,
        super::super::ic::layout_shape(layout),
        slot,
        &class_of(value.to_bits()),
    );
    let mut stage = super::super::Concrete::storing(heap);
    own_store(
        &mut stage,
        record as u64,
        u64::from(record_id),
        StoreGuard::Layout(layout),
        slot,
        (value.to_bits(), fact),
        (),
    )
    .is_some()
}

/// `hinted_own_store`'s fallback for a layout whose values are not packed inline: the extras' run,
/// or the arena run of a record with no narrow run.
///
/// # Safety
/// As `hinted_own_store`'s: `record` is the live record of `record_id`, whose layout is `layout`.
#[cold]
#[inline(never)]
unsafe fn hinted_form_store(
    heap: &mut crate::heap::Heap,
    record: *mut crate::heap::Object,
    record_id: u32,
    layout: LayoutId,
    form: u32,
    slot: u16,
    value: crate::Value,
) -> bool {
    if form & OBJECT.extras_form != 0 {
        return extras_form_store(heap, record, record_id, layout, slot, value);
    }
    if form != 0 {
        // A narrow run: the general store.
        return false;
    }
    // The arena form: the payload is the run's start (`Object::plain_arena_start`).
    // SAFETY: a live record, read before any write.
    let start = unsafe { (*record).proved_arena_start() };
    // SAFETY: the layout matched, so its run holds `slot`.
    unsafe { arena_own_store(heap, record_id, start, slot, value) }
}

/// `hinted_own_store` of a packed record: the value's narrow form into its half of the payload
/// word, behind the store gate. The value's fact is the slot's recorded type where its class is within it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn packed_own_store(
    heap: &mut crate::heap::Heap,
    record: *mut crate::heap::Object,
    record_id: u32,
    shape: ShapeId,
    slot: u16,
    value: crate::Value,
) -> bool {
    let record = record as u64;
    let fact = recorded_fact(heap, shape, slot, &class_of(value.to_bits()));
    let mut stage = super::super::Concrete::storing(heap);
    if gate_open(
        &mut stage,
        u64::from(record_id),
        (value.to_bits(), fact),
        (),
    )
    .is_none()
    {
        return false;
    }
    own_store_formed(&mut stage, (record, 0, slot), (value.to_bits(), fact), true, ()).is_some()
}

/// `value` into `slot` of the plain arena run starting at `start` of record `record_id`, behind
/// the store gate; false changes nothing when the gate refuses it.
///
/// # Safety
/// `start` is the run start of a layout that holds `slot`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn arena_own_store(
    heap: &mut crate::heap::Heap,
    record_id: u32,
    start: usize,
    slot: u16,
    value: crate::Value,
) -> bool {
    let class = class_of(value.to_bits());
    if !heap.store_unlogged_proven(super::super::StagedRecordSpace::Object, record_id, &class) {
        return false;
    }
    // SAFETY: the layout holds `slot` in its run; the gate admitted the write.
    unsafe {
        heap.arena_values_base()
            .cast_mut()
            .add(start + usize::from(slot))
            .write(value)
    };
    true
}

/// A hinted own-field store into a narrow run (`Object::formed_narrow_start`): `value`'s
/// narrow form at `slot` of record `record_id` where its layout id is `layout`, a
/// narrow run, and the store gate admits the write; false changes nothing (a value without a
/// narrow form leaves to the general store, which widens the run).
///
/// # Safety
/// `record_id` names a live object record of `heap`, whose shape's slot the hint covers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn concrete_narrow_store(
    heap: &mut crate::heap::Heap,
    record_id: u32,
    layout: LayoutId,
    slot: u16,
    value: crate::Value,
) -> bool {
    // SAFETY: the caller's contract; the gate reads the heap before any write.
    let record = unsafe { heap.unlogged_object_record(record_id) };
    // SAFETY: a live record, read before any write.
    let Some(start) = (unsafe { (*record).formed_narrow_start(layout) }) else {
        return false;
    };
    let class = class_of(value.to_bits());
    let Some(narrow) = crate::Value::narrow_of(&class) else {
        return false;
    };
    if !heap.store_unlogged_proven(super::super::StagedRecordSpace::Object, record_id, &class) {
        return false;
    }
    // SAFETY: the shape matched, so the run's halves hold `slot`; the gate admitted the write.
    unsafe {
        heap.arena_values_base()
            .cast::<u32>()
            .cast_mut()
            .add(STORE_NARROW_HALVES * start + usize::from(slot))
            .write(narrow)
    };
    true
}
