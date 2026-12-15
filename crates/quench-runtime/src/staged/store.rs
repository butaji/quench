//! An own data field's store as a staged operation: a record of a proved exact shape takes
//! a value at a slot, whichever of the two plain storage forms it keeps its values in. The
//! interpreter runs it on `Concrete`; a specializer emits it from the same rows.

use quench_edge::ShapeId;

use super::{ArenaStage, Stage};
use super::narrow::{narrow_form, packed_form, storable_form};
use super::object::{HALF_BYTES, inline_storage};
use super::region::Region;
use super::slot_store::{admitted_payload, admitted_word, gate_open, store_flat};
pub(crate) use super::slot_store::StoreTarget;
use quench_edge::LayoutId;
use super::value::{upper_is_int, upper_word};
use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
use crate::typed_ir::{Rep, Type};
use crate::{Value, ValueType};
#[cfg(not(stencil_build))]
use crate::typed_ir::SlotType;
#[cfg(not(stencil_build))]
use quench_edge::{Proven, SlotClass, class_of};

/// Use the recorded encoding only while it includes the class proved for this value.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(super) fn recorded_fact(
    heap: &crate::heap::Heap,
    shape: ShapeId,
    slot: u16,
    class: &Proven<SlotClass>,
) -> Type {
    let recorded = heap.slot_type(shape, usize::from(slot));
    if SlotType::from_type(recorded).edge_class().contains(*class.fact()) {
        recorded
    } else {
        Type::ANY
    }
}

/// Narrow halves a word of the values run holds: two u32 halves.
const STORE_NARROW_HALVES: usize = 2;

/// Stores `value` at `slot` of the object record at `record` (id `record_id`) where its exact
/// shape or layout matches `guard`, its values are plain (packed in its payload word or a run in the arena,
/// no extras), a packed slot can hold the value's narrow form and the store gate admits the
/// write; `None` (leaving at `miss`) otherwise, changing nothing. `fact` is the type the value
/// is proved to have (`recorded_fact`), which selects the narrow encoder.
#[inline(always)]
pub(crate) fn own_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    target: StoreTarget,
    slot: u16,
    (value, fact): (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    let payload = admitted_payload(stage, record, record_id, target, value, miss)?;
    let StoreTarget::Hint(layout) = target else {
        return own_store_with(stage, (record, payload, slot), (value, fact), miss);
    };
    // The hint is a layout id the record's matched: its form, packed, a flat run or values
    // behind extras, is a fact of the id (`ic::layout_form`), so the store takes its arm
    // with no flag test.
    let form = super::ic::layout_form(layout);
    if form & OBJECT.extras_form != 0 {
        return own_store_behind_extras(stage, record, form, slot, value);
    }
    let packed = form & OBJECT.inline_form != 0;
    own_store_formed(stage, (record, payload, slot), (value, fact), packed, miss)
}

/// Stores `value` at `slot` of the object part at `record` of a receiver outside the object
/// records, whose layout id is `layout`: the layout guard (`admitted_word`), then `gate`, the
/// receiver's own barrier, then the store in the form the id names, as `own_store` makes it.
#[inline(always)]
pub(crate) fn cell_own_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    (layout, slot): (LayoutId, u16),
    value: S::Word,
    miss: S::Miss,
    gate: impl FnOnce(&mut S, S::Miss) -> Option<()>,
) -> Option<()> {
    admitted_word(stage, record, StoreTarget::Hint(layout), miss)?;
    gate(stage, miss)?;
    let form = super::ic::layout_form(layout);
    if form & OBJECT.extras_form != 0 {
        return own_store_behind_extras(stage, record, form, slot, value);
    }
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let packed = form & OBJECT.inline_form != 0;
    own_store_formed(stage, (record, payload, slot), (value, Type::ANY), packed, miss)
}

/// The store of `value` at `slot` of the record at `record` whose layout id, of storage-form
/// bits `form` with extras, a guard matched: the flat run the extras address
/// (`object::proved_own_layout`, the read's layout), the word at the slot. `admitted_word` left
/// a record whose values the registry has readers of (`object::values_unobserved`).
#[inline(always)]
fn own_store_behind_extras<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    form: u32,
    slot: u16,
    value: S::Word,
) -> Option<()> {
    let shaped = super::proof::Shaped::of_guard(record);
    let layout = super::object::proved_own_layout(stage, shaped, form, usize::from(slot) + 1)?;
    let super::object::Slots::Flat(run) = layout.slots else {
        return None;
    };
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    let address = stage.add_imm(run, offset);
    super::slot_store::store_word(stage, address, value, Rep::Tagged);
    Some(())
}

/// `own_store_with` of a record whose form the caller knows and of a value nothing is proved
/// of: packed (`packed`), its narrow form into its half of the payload word, else into its run.
#[inline(always)]
fn own_store_formed<S: ArenaStage>(
    stage: &mut S,
    (record, payload, slot): (S::Word, S::Word, u16),
    (value, fact): (S::Word, Type),
    packed: bool,
    miss: S::Miss,
) -> Option<()> {
    if !packed {
        store_flat(stage, payload, slot, (value, Rep::Tagged));
        return Some(());
    }
    let narrow = narrow_form(stage, value, fact);
    let narrow = storable_form(stage, narrow, miss)?;
    let half = stage.site(OBJECT.payload_offset as u64 + u64::from(slot) * HALF_BYTES);
    let address = stage.add_imm(record, half);
    stage.store_u32(Region::Payload.mutable(), address, 0, narrow);
    Some(())
}

/// `own_store` for a record whose exact shape the caller proved: the same gate and storage
/// decisions, leaving the shape test to whoever holds its proof (`property_write::in_place`).
/// `fact` is what the frame proved of `value` (`PropertyFrame::value_fact`): it folds the gate
/// and selects the narrow encoder.
#[inline(always)]
pub(crate) fn own_store_proved<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    slot: u16,
    value: (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    // The arm proved the slot's type holds `value` (`fact`): the store observes nothing.
    super::slot_store::held_gate_open(stage, record_id, value, miss)?;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    own_store_with(stage, (record, payload, slot), value, miss)
}

/// `own_store_proved` of a record whose layout the caller proved keeps its values in a plain arena
/// run (`StoreArm::layout`): the gate, then the word into the run, with no form test.
#[inline(always)]
pub(crate) fn own_store_flat_proved<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    slot: u16,
    value: (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    super::slot_store::held_gate_open(stage, record_id, value, miss)?;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    store_flat(stage, payload, slot, (value.0, Rep::Tagged));
    Some(())
}

/// The storage arms of an own store whose guards have passed: a packed slot takes the narrow
/// form of `value`, a flat one any value.
#[inline(always)]
fn own_store_with<S: ArenaStage>(
    stage: &mut S,
    (record, payload, slot): (S::Word, S::Word, u16),
    (value, fact): (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    let inline = inline_storage(stage, record);
    // A packed slot needs the value's narrow form; a flat one takes any value.
    let narrow = packed_form(stage, inline, value, fact, miss)?;
    stage.choose(
        inline,
        #[inline(always)]
        |stage| {
            let half = stage.site(OBJECT.payload_offset as u64 + u64::from(slot) * HALF_BYTES);
            let address = stage.add_imm(record, half);
            stage.store_u32(Region::Payload.mutable(), address, 0, narrow);
            stage.constant(0)
        },
        #[inline(always)]
        |stage| {
            store_flat(stage, payload, slot, (value, Rep::Tagged));
            stage.constant(0)
        },
    );
    Some(())
}

/// Whether `bits` is a value of the type `holds` names: an int32, a direct object, `null` or
/// `undefined`, each where `holds` has it. A slot of that type then keeps its representation
/// under the store (`StoreArm::of`): no value widens it.
#[inline(always)]
pub(crate) fn slot_holds<S: Stage>(stage: &mut S, bits: S::Word, holds: Type) -> S::Cond {
    let mut held = stage.ult(bits, bits);
    if Type::INT32.is_subtype(holds) {
        let upper = upper_word(stage, bits);
        let integer = upper_is_int(stage, upper);
        held = stage.any(held, integer);
    }
    if Type::DIRECT_OBJECT_FAMILY.is_subtype(holds) {
        let object = super::value::is_kind(stage, bits, super::value::Kind::DirectObject);
        held = stage.any(held, object);
    }
    for (class, constant) in [
        (ValueType::Null, Value::NULL),
        (ValueType::Undefined, Value::UNDEFINED),
    ] {
        if Type::language(class).is_subtype(holds) {
            let named = stage.eq_imm(bits, constant.to_bits());
            held = stage.any(held, named);
        }
    }
    held
}

#[cfg(not(stencil_build))]
/// The interpreter's reading of `own_store`: `value` stored at `slot` of object record
/// `record_id` of `heap` where its shape or layout matches `guard`. A result of false changes nothing.
///
/// # Safety
/// `record_id` names a live object record of `heap`, whose shape's slot the hint covers.
#[inline(always)]
pub(crate) unsafe fn concrete_own_store(
    heap: &mut crate::heap::Heap,
    record_id: u32,
    target: StoreTarget,
    slot: u16,
    value: crate::Value,
) -> bool {
    // SAFETY: the caller's contract; the gate reads the heap before any write.
    let record = unsafe { heap.unlogged_object_record(record_id) };
    let shape = match target {
        // SAFETY: a live record, read before any write.
        StoreTarget::Hint(layout) => return unsafe { hinted_own_store(heap, record, record_id, layout, slot, value) },
        StoreTarget::Shape(shape) => shape,
    };
    // The common form first, as `own_store` takes it: a plain object's arena run, whose start
    // is the payload itself, after the same store gate. An exact shape equals the record's
    // word in the arena form alone, so one compare proves the shape and the form
    // (`Object::formed_plain_start`). Packed inline values and every miss take the staged
    // store, which changes nothing on a miss.
    // SAFETY: a live record, read before any write.
    if let Some(start) = unsafe { (*record).formed_plain_start(shape.raw()) } {
        // SAFETY: the shape matched, so its run holds `slot`.
        return unsafe { arena_own_store(heap, record_id, start, slot, value) };
    }
    staged_own_store(heap, record, record_id, shape, slot, value)
}

#[cfg(not(stencil_build))]
/// `concrete_own_store` of a record whose shape is not proved: the staged `own_store`, unhinted.
#[inline(always)]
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
    let mut stage = super::Concrete::storing(heap);
    own_store(
        &mut stage,
        record,
        u64::from(record_id),
        StoreTarget::Shape(shape),
        slot,
        (value.to_bits(), fact),
        (),
    )
    .is_some()
}

#[cfg(not(stencil_build))]
/// The type a store of a value of exact class `class` at `slot` of `shape` writes it under: the
/// slot's recorded type where the value's class is within the recorded class (one class
/// compare, the store's proof), else `Type::ANY`. An int32 value's class is its exact type, so
/// it is `Type::INT32` whatever wider type the slot records: the narrow encoder then takes its
/// integer arm alone (`narrow::narrow_form`).
#[inline(always)]
pub(crate) fn recorded_fact(
    heap: &crate::heap::Heap,
    shape: ShapeId,
    slot: u16,
    class: &Proven<SlotClass>,
) -> Type {
    let recorded = heap.slot_type(shape, usize::from(slot));
    if !SlotType::from_type(recorded).edge_class().contains(*class.fact()) {
        Type::ANY
    } else if *class.fact() == SlotClass(slot_class::INT32) {
        Type::INT32
    } else {
        recorded
    }
}

#[cfg(not(stencil_build))]
/// `concrete_own_store` of a hinted store. A hinted store's layout id (`Object::hint_layout`)
/// names the shape and the form: one compare of the record's own word, then the form the id's
/// entry tells picks the arm, as `own_store` does for a hint, without its second compare.
///
/// # Safety
/// `record` is the live object record of `record_id` (`unlogged_object_record`).
#[inline(always)]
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
    let form = super::ic::layout_form(layout);
    if form == OBJECT.inline_form {
        return packed_own_store(heap, record, record_id, super::ic::layout_shape(layout), slot, value);
    }
    if form & OBJECT.extras_form != 0 {
        // Values behind extras: the staged hinted store addresses the run the extras hold.
        let shape = super::ic::layout_shape(layout);
        let fact = recorded_fact(heap, shape, slot, &class_of(value.to_bits()));
        let mut stage = super::Concrete::storing(heap);
        return own_store(&mut stage, record as u64, u64::from(record_id), StoreTarget::Hint(layout), slot, (value.to_bits(), fact), ())
            .is_some();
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

#[cfg(not(stencil_build))]
/// `hinted_own_store` of a packed record: the value's narrow form into its half of the payload
/// word, behind the store gate. The value's fact is the slot's recorded type where its class is within it.
#[inline(always)]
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
    let mut stage = super::Concrete::storing(heap);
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

#[cfg(not(stencil_build))]
/// `value` into `slot` of the plain arena run starting at `start` of record `record_id`, behind
/// the store gate; false changes nothing when the gate refuses it.
///
/// # Safety
/// `start` is the run start of a layout that holds `slot`.
#[inline(always)]
unsafe fn arena_own_store(
    heap: &mut crate::heap::Heap,
    record_id: u32,
    start: usize,
    slot: u16,
    value: crate::Value,
) -> bool {
    let class = class_of(value.to_bits());
    if !heap.store_unlogged_proven(super::StagedRecordSpace::Object, record_id, &class) {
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

#[cfg(not(stencil_build))]
/// A hinted own-field store into a narrow run (`Object::formed_narrow_start`): `value`'s
/// narrow form at `slot` of record `record_id` where its layout id is `layout`, a
/// narrow run, and the store gate admits the write; false changes nothing (a value without a
/// narrow form leaves to the general store, which widens the run).
///
/// # Safety
/// `record_id` names a live object record of `heap`, whose shape's slot the hint covers.
#[inline(always)]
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
    if !heap.store_unlogged_proven(super::StagedRecordSpace::Object, record_id, &class) {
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

#[cfg(test)]
mod tests;
