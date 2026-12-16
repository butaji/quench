//! The pieces of an own data field's store that a flat run of arena values shares: the guards
//! that admit the write and the write itself. `store.rs` composes them with the packed arm; a
//! stencil row for a site whose storage the hint proved flat (`Form::Arena`) composes them
//! alone, so its slot operand is the run's byte offset and nothing else.

use quench_edge::id::{LayoutId, ShapeId};

use super::{ArenaStage, Stage};
use super::narrow::packed_form;
use super::object::{
    Form, HALF_BYTES, arena_run, flat_run, inline_storage, recorded_shape, storage_form,
};
use super::region::Region;
use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
use crate::typed_ir::{Rep, Type};

/// Evidence selected at the store site. A layout also determines the storage form.
#[derive(Clone, Copy)]
pub(crate) enum StoreGuard {
    Shape(ShapeId),
    Layout(LayoutId),
}

/// A shape guard checks the auxiliary word and excludes displaced storage.
/// A layout guard matches the entire layout id and admits only forms the row can store.
/// A miss leaves the record unchanged.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admitted_word<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    guard: StoreGuard,
    miss: S::Miss,
) -> Option<S::Word> {
    let layout = match guard {
        StoreGuard::Shape(shape) => return recorded_word(stage, record, shape, miss),
        StoreGuard::Layout(layout) => layout,
    };
    let id = super::ic::layout_id(stage, record);
    let same = {
        let expected = stage.site(u64::from(layout.raw()));
        stage.eq_imm(id, expected)
    };
    stage.guard(same, miss)?;
    // A hint of a narrow run admits no store here: the form is the id's fact, read once the
    // id matched (a cleared hint names no layout). Values behind extras are a flat run the
    // caller addresses through the extras (`store::own_store`, `proved_own_layout`), unless
    // the registry has readers of them (`object::values_unobserved`): the VM's store retires them.
    let form = super::ic::layout_form(layout);
    if form & (OBJECT.narrow_form | OBJECT.extras_form) != 0 {
        let admitted = if form & OBJECT.narrow_form != 0 {
            let never = stage.constant(0);
            stage.ne_imm(never, 0u32)
        } else {
            super::object::values_unobserved(stage, record)
        };
        stage.guard(admitted, miss)?;
    }
    Some(id)
}

/// `admitted_word` of a recorded shape: the record's word, read once, names the shape, and its
/// values are plain.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn recorded_word<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    shape: ShapeId,
    miss: S::Miss,
) -> Option<S::Word> {
    let word = super::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.auxiliary_offset,
    );
    let exact = recorded_shape(stage, word);
    let shape = stage.shape_site(shape);
    let same = stage.eq_imm(exact, shape);
    stage.guard(same, miss)?;
    // Neither extras nor a narrow run: the payload is a packed word or a wide run's start.
    let displaced = storage_form(stage, word, OBJECT.extras_form | OBJECT.narrow_form);
    let plain = stage.not(displaced);
    stage.guard(plain, miss)?;
    Some(word)
}

/// Whether a store admits in place: the dispatch word `specialized` says the run stores specialized
/// (a run that does not leaves). It takes the atom at the next site hole, so the hole stays numbered.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn store_admitted<S: Stage>(
    stage: &mut S,
    specialized: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let on = stage.ne_imm(specialized, 0u32);
    stage.guard(on, miss)?;
    let _atom = stage.site(0);
    Some(())
}

/// The payload word of the record at `record` (id `record_id`) once a store of `value` may
/// proceed: its exact shape is `shape` (`admitted_word`), the store gate admits the write and
/// its values are plain; `None` (leaving at `miss`) otherwise, changing nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admitted_payload<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    guard: StoreGuard,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    admitted_word(stage, record, guard, miss)?;
    gated_payload(stage, record, record_id, (value, Type::ANY), miss)
}

/// Continues where a store of `value`, which the frame proved of type `fact`, into record
/// `record_id` needs no barrier log. An immediate type (`Type::IMMEDIATE`) names no heap
/// record, so it asks only whether old records keep counts (`Stage::immediate_store_open`), under
/// which overwriting a reference still logs; any other value asks the stage's gate.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn gate_open<S: Stage>(
    stage: &mut S,
    record_id: S::Word,
    value: (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    gate_open_as::<S, false>(stage, record_id, value, miss)
}

/// `gate_open` and `held_gate_open`, one body: `HELD` picks the held store's gate (the barrier's
/// log alone) over the full one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn gate_open_as<S: Stage, const HELD: bool>(
    stage: &mut S,
    record_id: S::Word,
    (value, fact): (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    if fact.is_subtype(Type::IMMEDIATE) {
        let open = stage.immediate_store_open();
        return stage.guard(open, miss);
    }
    let space = super::StagedRecordSpace::Object;
    let open = if HELD {
        stage.held_store_gate(space, record_id, value)
    } else {
        stage.store_gate(space, record_id, value)
    };
    stage.guard(open, miss)
}

/// `gate_open` of a store whose value the slot's type holds (`Stage::held_store_gate`): the
/// barrier's log alone, no slot observation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn held_gate_open<S: Stage>(
    stage: &mut S,
    record_id: S::Word,
    value: (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    gate_open_as::<S, true>(stage, record_id, value, miss)
}

/// The payload word of the record at `record` once the gate admits `value` (of `fact`) and its
/// values are plain (no extras); the exact shape is the caller's proof (`property_write::in_place`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn gated_payload<S: Stage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    value: (S::Word, Type),
    miss: S::Miss,
) -> Option<S::Word> {
    gate_open(stage, record_id, value, miss)?;
    Some(stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    ))
}

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Stores `value`, a word in `rep`'s encoding, at `slot` of the flat run the plain `payload` word
/// addresses; the slot is a per-site operand, so its byte offset is a hole.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn store_flat<S: ArenaStage>(
    stage: &mut S,
    payload: S::Word,
    slot: u16,
    (value, rep): (S::Word, Rep),
) {
    let run = arena_run(stage, payload);
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    let address = stage.add_imm(run, offset);
    store_word(stage, address, value, rep);
}

/// `own_store` of a recorded shape: the guards of `admitted_payload` (the gate passes a `fact`
/// proved immediate), then the run's slot, or the slot's half where the record keeps its values
/// packed (`store_packed`); `None` (leaving at `miss`, changing nothing) where a guard fails.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
pub(crate) fn own_flat_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    shape: ShapeId,
    slot: u16,
    (value, rep, fact): (S::Word, Rep, Type),
    miss: S::Miss,
) -> Option<()> {
    let word = admitted_word(stage, record, StoreGuard::Shape(shape), miss)?;
    let payload = gated_payload(stage, record, record_id, (value, fact), miss)?;
    let inline = storage_form(stage, word, OBJECT.inline_form);
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    stage.choose_leaving(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            store_packed(stage, record, offset, value, miss)?;
            Some(stage.constant(0))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let run = arena_run(stage, payload);
            let address = stage.add_imm(run, offset);
            store_word(stage, address, value, rep);
            Some(stage.constant(0))
        },
    )?;
    Some(())
}

/// `value`'s narrow form written in the half of the packed record at `record` of the slot whose
/// flat byte offset is `offset` (a half is half a flat word); `None` (leaving at `miss`, nothing
/// written) where the value has no narrow form.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
fn store_packed<S: Stage>(
    stage: &mut S,
    record: S::Word,
    offset: S::Imm,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let narrow = super::narrow::narrow_form(stage, value, Type::ANY);
    let narrow = super::narrow::storable_form(stage, narrow, miss)?;
    let zero = stage.constant(0);
    let wide = stage.add_imm(zero, offset);
    let half = stage.shr_imm(wide, 1u64);
    let address = stage.add(record, half);
    stage.store_u32(
        Region::Payload.mutable(),
        address,
        OBJECT.payload_offset as i32,
        narrow,
    );
    Some(())
}

/// The packed form's half of a slot is half its flat run's word: a known store's one slot operand
/// (the run's byte offset) addresses both forms.
const _: () = assert!(OBJECT.property_value_size as u64 == 2 * HALF_BYTES);

/// `value` written at `slot` of the record at `record`, a direct object, once its auxiliary word
/// proves the exact shape `shape` (`None`, leaving at `miss` with nothing written, otherwise): with
/// plain wide flat values (the auxiliary word is the shape with no storage-form bit set,
/// `recorded_shape`), or with its values packed
/// in the record (`OBJECT.inline_form`, as a small constructor's objects are), which take the
/// value's narrow form in the slot's half of the payload, leaving where it has none. What the
/// store to a receiver known to be a direct object runs (`base_region::proofs`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
pub(crate) fn proved_known_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    shape: ShapeId,
    slot: u16,
    (value, rep): (S::Word, Rep),
    miss: S::Miss,
) -> Option<()> {
    let word = super::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.auxiliary_offset,
    );
    // The operands in the order the flat rows name them: the shape, then the slot's byte offset.
    let shape = stage.shape_site(shape);
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    let flat = stage.eq_imm(word, shape);
    stage.choose_leaving(
        flat,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| known_flat_store(stage, record, offset, (value, rep)),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        move |stage| packed_known_store(stage, record, word, shape, offset, value, miss),
    )?;
    Some(())
}

/// `value` written at the flat run's slot `offset` of the record at `record`, whose flat word
/// proved the shape.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
fn known_flat_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    offset: S::Imm,
    (value, rep): (S::Word, Rep),
) -> Option<S::Word> {
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let run = arena_run(stage, payload);
    let address = stage.add_imm(run, offset);
    store_word(stage, address, value, rep);
    Some(stage.constant(0))
}

/// `proved_known_store` off the flat word: the same shape packed, its word the shape with the
/// inline bit alone, whose slot's half takes the value's narrow form; `None` (leaving at `miss`)
/// where the shape differs or the value has no narrow form.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
#[cfg(stencil_build)]
fn packed_known_store<S: Stage>(
    stage: &mut S,
    record: S::Word,
    word: S::Word,
    shape: S::Imm,
    offset: S::Imm,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let bare = stage.and_imm(word, u64::from(!OBJECT.inline_form));
    let packed = stage.eq_imm(bare, shape);
    stage.guard(packed, miss)?;
    store_packed(stage, record, offset, value, miss)?;
    Some(stage.constant(0))
}

/// `value` written at flat `slot` of the record at `record`, which a compare proved of the slot's
/// shape with plain flat values; the value is one the slot's observed type holds, so the store gate does not apply.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
pub(crate) fn proved_flat_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    slot: u16,
    (value, rep): (S::Word, Rep),
) {
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    store_flat(stage, payload, slot, (value, rep));
}

/// `value`, a word in `rep`'s encoding, written at `slot`, a word (the shapes' storage length or a cache
/// entry's slot), of the plain object at `record` whose `payload` word the caller read and proved plain,
/// with its values in `form`:
/// a half of the payload word for a packed object, which needs the value's narrow form, or the arena
/// run's slot. A form the site proved is guarded, not decoded; `None` (leaving at `miss`, nothing
/// written) where the object is in the other form, a packed slot cannot hold the value, or the
/// run is narrow (`object::narrow_run`), whose halves take no wide value.
/// `fact` is the type the value is proved to have (the slot's recorded type where the value's class
/// is within it, `Type::ANY` where no caller knows one); it selects the narrow encoder.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn store_slot<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    payload: S::Word,
    slot: S::Word,
    form: Form,
    fact: Type,
    (value, rep): (S::Word, Rep),
    miss: S::Miss,
) -> Option<()> {
    debug_assert!(
        rep != Rep::Float64 || form == Form::Arena,
        "a packed slot holds a narrow value, never a raw double"
    );
    let inline = inline_storage(stage, record);
    let narrow = admitted_form(stage, inline, value, form, fact, miss)?;
    stage.choose_leaving(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| packed_slot_store(stage, record, slot, narrow),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        move |stage| flat_slot_store(stage, payload, slot, (value, rep), miss),
    )?;
    Some(())
}

/// The guard of a store's `form` against the record's `inline` storage, then the narrow form the
/// packed slot takes: a flat slot takes any value, so its form is `0` and unused.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn admitted_form<S: Stage>(
    stage: &mut S,
    inline: S::Cond,
    value: S::Word,
    form: Form,
    fact: Type,
    miss: S::Miss,
) -> Option<S::Word> {
    match form {
        Form::Packed => stage.guard(inline, miss)?,
        Form::Arena => {
            let flat = stage.not(inline);
            stage.guard(flat, miss)?;
        }
        Form::Either => {}
    }
    // A packed slot needs the value's narrow form; a flat one takes any value.
    if form == Form::Arena {
        Some(stage.constant(0))
    } else {
        packed_form(stage, inline, value, fact, miss)
    }
}

/// The packed record's half at the slot `slot` takes the value's `narrow` form.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn packed_slot_store<S: Stage>(
    stage: &mut S,
    record: S::Word,
    slot: S::Word,
    narrow: S::Word,
) -> Option<S::Word> {
    let half = stage.mul_imm(slot, HALF_BYTES);
    let address = stage.add(record, half);
    stage.store_u32(
        Region::Payload.mutable(),
        address,
        OBJECT.payload_offset as i32,
        narrow,
    );
    Some(stage.constant(0))
}

/// The flat run of the object `payload` addresses takes the value at the slot `slot`, its
/// fallback when the record is not packed.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn flat_slot_store<S: ArenaStage>(
    stage: &mut S,
    payload: S::Word,
    slot: S::Word,
    (value, rep): (S::Word, Rep),
    miss: S::Miss,
) -> Option<S::Word> {
    let run = flat_run(stage, payload, miss)?;
    let offset = stage.mul_imm(slot, OBJECT.property_value_size as u64);
    let address = stage.add(run, offset);
    store_word(stage, address, value, rep);
    Some(stage.constant(0))
}

/// `value`, a word in `rep`'s encoding, written at the arena slot `address`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn store_word<S: Stage>(
    stage: &mut S,
    address: S::Word,
    value: S::Word,
    rep: Rep,
) {
    match rep {
        Rep::Float64 => {
            stage.store_f64(Region::ObjectSlots.mutable(), address, 0, value)
        }
        Rep::Int32 | Rep::Int64 | Rep::Tagged => {
            stage.store_u64(Region::ObjectSlots.mutable(), address, 0, value)
        }
    }
}
