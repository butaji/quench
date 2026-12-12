//! Object storage layouts as staged reads: where a record of a proved exact shape keeps its
//! named values, and how a narrow value decodes. The interpreter reads them on `Concrete`; a
//! specializer emits them.

use super::region::Region;
use super::{Stage, Table};
use crate::heap::{NATIVE_OBJECT_LAYOUT as OBJECT, PlainPropertyStorage};
use crate::value::ValueLayout;

#[path = "object/layout.rs"]
mod layout;
#[path = "object/read.rs"]
mod read;
#[path = "object/walk.rs"]
mod walk;

pub use layout::arena_extras_layout;
pub(crate) use layout::{formed_own_layout, own_layout, proved_own_layout};
pub use read::{concrete_own_read, decode_narrow_through};
pub(crate) use read::{decode_narrow, read_slot, read_slot_at, read_slot_value};
use walk::{INSTANCEOF_WALK_LINKS, WALK_FAILS, WALK_HOLDS, WALK_UNDECIDED};
pub(crate) use walk::{instance_decision, instanceof_by_words, walk_prototypes_loop};
pub use walk::{proto_link, proto_object_record_id, walk_prototypes};

/// Bytes in a layout table entry's stride unit: a `Value` word of the layout table.
const LAYOUT_ENTRY_BYTES: u64 = 8;
/// Bits in a byte, for a narrow slot's byte offset.
const OBJECT_BYTE_BITS: u32 = 8;

/// Bytes in one half of a packed payload word, the stride of a packed slot.
pub(crate) const HALF_BYTES: u64 = std::mem::size_of::<u32>() as u64;

/// What a site proved about where an object of an exact shape keeps its values. It is a
/// static input: a specializer reads no word to learn it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Form {
    /// Packed narrow values in the payload word (`PlainPropertyStorage::PackedInline`).
    Packed,
    /// A flat run in the property arena (`PlainPropertyStorage::Arena`).
    Arena,
    /// Either, as the record's inline flag says at run time.
    Either,
}

impl Form {
    /// The form a site's observed storage and its shape's length leave possible: only a shape
    /// that fits the payload word can be packed.
    #[inline(always)]
    pub fn of(storage: Option<PlainPropertyStorage>, storage_len: usize) -> Self {
        match storage {
            Some(PlainPropertyStorage::PackedInline) => Self::Packed,
            Some(PlainPropertyStorage::Arena) => Self::Arena,
            None if storage_len <= OBJECT.inline_property_count => Self::Either,
            None => Self::Arena,
        }
    }
}

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// How packed values are read: from the record at each read, since a store may reach them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PackedAccess {
    Reload,
}

/// Packed narrow values: the record that holds them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Packed<W> {
    Record(W),
}

/// Where an object of a proved exact shape keeps its named values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slots<W, C> {
    Packed(Packed<W>),
    /// The address of value zero of a flat run of wide values: the arena's, or the inline
    /// values extras displaced.
    Flat(W),
    /// Packed or flat, as `inline` says; `flat` is the run's address where it is flat.
    Either {
        packed: Packed<W>,
        inline: C,
        flat: W,
    },
    /// The address of word zero of a narrow run (`value_vec::NARROW_FORM`): value `i` is the
    /// narrow word at byte `4 * i` (little-endian halves, the lower first). Only a stage that
    /// decides the form at run time (the interpreter) reads one; a specializer's residual
    /// leaves at its miss instead.
    Narrow(W),
}

/// The layout of one object record and how many values its shape holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Layout<W, C> {
    pub slots: Slots<W, C>,
    pub storage_len: usize,
}

/// The address of the table entry of the record's layout (`heap::layouts`), which holds its
/// header words: the layout id is the one word of them the record keeps.
#[inline(always)]
pub(crate) fn layout_entry<S: Stage>(
    stage: &mut S,
    at: super::region::Access,
    record: S::Word,
) -> S::Word {
    let id = stage.load_u32(at, record, OBJECT.layout_offset as i32);
    let base = stage.table(super::Table::Layouts);
    let offset = stage.mul_imm(id, LAYOUT_ENTRY_BYTES);
    stage.add(base, offset)
}

/// The record's header word at `offset` in its layout's entry (`OBJECT.meta_offset`,
/// `OBJECT.auxiliary_offset`), its layout id read as `at`.
#[inline(always)]
pub(crate) fn header_u32<S: Stage>(
    stage: &mut S,
    at: super::region::Access,
    record: S::Word,
    offset: usize,
) -> S::Word {
    let entry = layout_entry(stage, at, record);
    stage.load_u32(Region::HeapMeta.readonly(), entry, offset as i32)
}

/// The record's inline-storage flag (`Object::meta`), true where its values are inline.
#[inline(always)]
pub fn inline_storage<S: Stage>(stage: &mut S, record: S::Word) -> S::Cond {
    let meta = header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.meta_offset,
    );
    let inline = stage.and_imm(meta, u64::from(OBJECT.inline_storage_mask));
    stage.ne_imm(inline, 0u32)
}

/// Whether an object's payload word points at its extras (`Object::payload`).
#[inline(always)]
pub fn has_extras<S: Stage>(stage: &mut S, payload: S::Word) -> S::Cond {
    let tag = stage.and_imm(payload, OBJECT.extras_tag_mask);
    stage.eq_imm(tag, OBJECT.extras_tag)
}

/// Whether an object's payload word holds plain storage, no extras: `has_extras` negated.
#[inline(always)]
pub fn plain_payload<S: Stage>(stage: &mut S, payload: S::Word) -> S::Cond {
    let tag = stage.and_imm(payload, OBJECT.extras_tag_mask);
    stage.ne_imm(tag, OBJECT.extras_tag)
}

/// The extras an object's payload word points at, once `has_extras` holds.
#[inline(always)]
pub fn extras_pointer<S: Stage>(stage: &mut S, payload: S::Word) -> S::Word {
    stage.and_imm(payload, !OBJECT.extras_tag_mask)
}

/// The record's exact shape as every cache records it (`Object::exact_shape`): its auxiliary
/// word without the storage-form bits (`storage_form`).
#[inline(always)]
pub(crate) fn exact_shape<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    let word = aux_word(stage, record);
    recorded_shape(stage, word)
}

/// The record's whole auxiliary word: its shape and storage-form bits (`recorded_shape`, `storage_form`).
#[inline(always)]
pub(crate) fn aux_word<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.auxiliary_offset,
    )
}

/// `exact_shape` of an auxiliary word already loaded.
#[inline(always)]
pub(crate) fn recorded_shape<S: Stage>(stage: &mut S, word: S::Word) -> S::Word {
    stage.and_imm(
        word,
        u64::from(
            !(OBJECT.inline_form
                | OBJECT.extras_form
                | OBJECT.narrow_form
                | OBJECT.meta_descriptor_bits),
        ),
    )
}

/// Whether the storage-form bit `bit` (`OBJECT.inline_form`, `OBJECT.extras_form`) is set in
/// the auxiliary word `word` loaded from a record. Every writer of the header's inline flag or
/// the payload's extras tag keeps these bits current (`Object::storage_form`), so a record's
/// word answers `inline_storage` and `has_extras` without loading the header or the payload.
#[inline(always)]
pub(crate) fn storage_form<S: Stage>(stage: &mut S, word: S::Word, bit: u32) -> S::Cond {
    let set = stage.and_imm(word, u64::from(bit));
    stage.ne_imm(set, 0u32)
}

/// The walk's answer for `value`: a direct object's chain, `fails` for a primitive, else undecided.
#[inline(always)]
fn instance_answer<S: Stage>(
    stage: &mut S,
    records: S::Word,
    value: S::Word,
    target: S::Word,
) -> S::Word {
    let direct = super::value::is_direct_object(stage, value);
    stage.choose(
        direct,
        #[inline(always)]
        |stage| {
            let id = super::value::direct_object_id(stage, value);
            let record = object_record_at(stage, records, id);
            let (decided, holds) =
                stage.walk_prototypes(records, record, target, INSTANCEOF_WALK_LINKS);
            let (fails, holding, undecided) = (
                stage.constant(WALK_FAILS),
                stage.constant(WALK_HOLDS),
                stage.constant(WALK_UNDECIDED),
            );
            let answer = stage.select(holds, holding, fails);
            stage.select(decided, answer, undecided)
        },
        #[inline(always)]
        |stage| {
            let tag = stage.and_imm(value, ValueLayout::TAG_MASK);
            let heap = stage.eq_imm(tag, ValueLayout::HEAP_TAG);
            let immediate = stage.not(heap);
            let string = super::value::is_direct_string(stage, value);
            let primitive = stage.any(immediate, string);
            let (fails, undecided) = (stage.constant(WALK_FAILS), stage.constant(WALK_UNDECIDED));
            stage.select(primitive, fails, undecided)
        },
    )
}

/// The address of object record `id` in the record table at `records`.
#[inline(always)]
pub fn object_record_at<S: Stage>(stage: &mut S, records: S::Word, id: S::Word) -> S::Word {
    let offset = stage.mul_imm(id, OBJECT.record_size as u64);
    stage.add(records, offset)
}

/// The id and address of the object record the direct object reference `bits` names, in the
/// record table at `records`; `miss` for any other word, or where the VM has no table (zero).
/// The Cranelift projection of the same read is `ObjectRecord::prove`.
#[inline(always)]
#[allow(dead_code)] // read by the stencil build (`quench-bjit/stencils/ic_rows.rs`), which includes this file
pub(crate) fn direct_object_record<S: Stage>(
    stage: &mut S,
    bits: S::Word,
    records: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let object = super::value::is_direct_object(stage, bits);
    stage.guard(object, miss)?;
    let present = stage.ne_imm(records, 0u32);
    stage.guard(present, miss)?;
    let id = stage.and_imm(bits, u64::from(u32::MAX));
    Some((id, object_record_at(stage, records, id)))
}

/// The address of the first arena value of the run starting at `start`.
#[inline(always)]
pub(crate) fn arena_run<S: Stage>(stage: &mut S, start: S::Word) -> S::Word {
    let start = stage.and_imm(start, u64::from(OBJECT.storage_start_mask));
    let offset = stage.mul_imm(start, OBJECT.property_value_size as u64);
    let base = stage.table(Table::PropertyValues);
    stage.add(base, offset)
}

/// The arena run a field slot binds: the address of value `slot` of the run of `length` values at
/// `values`, and how many values remain from it (none where the slot lies outside the run). An
/// address formed outside the run grants no permission to dereference it.
#[inline(always)]
pub fn bind_arena_slot<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    slot: S::Word,
) -> (S::Word, S::Word) {
    let fits = stage.ult(slot, length);
    let difference = stage.sub(length, slot);
    let none = stage.constant(0);
    let remaining = stage.select(fits, difference, none);
    let offset = stage.mul_imm(slot, OBJECT.property_value_size as u64);
    (stage.add(values, offset), remaining)
}

/// The address of value `position` of the run of `length` values at `values`; `None` (leaving at
/// `miss`) at or past its end.
#[inline(always)]
pub fn arena_slot_address<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    position: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let within = stage.ult(position, length);
    stage.guard(within, miss)?;
    let offset = stage.mul_imm(position, OBJECT.property_value_size as u64);
    Some(stage.add(values, offset))
}

/// The slots of a plain object in `form`: packed in its payload or a run in the arena, the
/// inline flag decided by the stage, guarded, or left to the read.
#[inline(always)]
fn plain_slots<S: Stage>(
    stage: &mut S,
    payload: S::Word,
    packed: Packed<S::Word>,
    inline: S::Cond,
    form: Form,
    miss: S::Miss,
) -> Option<Slots<S::Word, S::Cond>> {
    let flat = match stage.known(inline) {
        Some(inline) => !inline,
        None => match form {
            Form::Packed => {
                stage.guard(inline, miss)?;
                false
            }
            Form::Arena => {
                let flat = stage.not(inline);
                stage.guard(flat, miss)?;
                true
            }
            Form::Either => {
                // A narrow run on the flat side leaves: only the interpreter reads one.
                let narrow = narrow_run(stage, payload);
                let wide = stage.not(narrow);
                let admitted = stage.any(inline, wide);
                stage.guard(admitted, miss)?;
                let flat = either_flat(stage, payload, inline);
                return Some(Slots::Either {
                    packed,
                    inline,
                    flat,
                });
            }
        },
    };
    flat_slots(stage, payload, packed, flat, miss)
}

/// The flat address of an `Either` object's slots: the arena run where `inline` is false, `0` (unused)
/// where the values are inline.
#[inline(always)]
fn either_flat<S: Stage>(stage: &mut S, payload: S::Word, inline: S::Cond) -> S::Word {
    stage.choose(
        inline,
        #[inline(always)]
        |stage| stage.constant(0),
        #[inline(always)]
        |stage| arena_run(stage, payload),
    )
}

/// The slots of a plain object whose inline flag left it `flat`, or packed. A flat object's run may be
/// narrow (`NARROW_RUN_TAG` beside its start): the interpreter reads it, a specializer leaves.
#[inline(always)]
fn flat_slots<S: Stage>(
    stage: &mut S,
    payload: S::Word,
    packed: Packed<S::Word>,
    flat: bool,
    miss: S::Miss,
) -> Option<Slots<S::Word, S::Cond>> {
    if !flat {
        return Some(Slots::Packed(packed));
    }
    let narrow = narrow_run(stage, payload);
    if stage.known(narrow) == Some(true) {
        return Some(Slots::Narrow(arena_run(stage, payload)));
    }
    let wide = stage.not(narrow);
    stage.guard(wide, miss)?;
    Some(Slots::Flat(arena_run(stage, payload)))
}

/// The payload word of the record at `record` (`Object::payload`), read where a layout needs it.
#[inline(always)]
fn payload_word<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    )
}

/// The address of value zero of the wide run a plain object's `payload` word names outside
/// inline storage: `None` (leaving at `miss`) for a narrow run, whose words are halves.
#[inline(always)]
pub(crate) fn flat_run<S: Stage>(
    stage: &mut S,
    payload: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let narrow = narrow_run(stage, payload);
    let wide = stage.not(narrow);
    stage.guard(wide, miss)?;
    Some(arena_run(stage, payload))
}

/// Whether a plain object's payload word, outside inline storage, names a narrow run.
#[inline(always)]
pub(crate) fn narrow_run<S: Stage>(stage: &mut S, payload: S::Word) -> S::Cond {
    let tag = stage.and_imm(payload, OBJECT.narrow_run_tag);
    stage.ne_imm(tag, 0u32)
}
