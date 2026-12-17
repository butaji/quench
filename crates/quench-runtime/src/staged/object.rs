//! Object storage layouts as staged reads: where a record of a proved exact shape keeps its
//! named values, and how a narrow value decodes. The interpreter reads them on `Concrete`; a
//! specializer emits them.

use super::region::Region;
use super::stage::{Family, Id, IdField, family_base, id_of_bits, id_of_index, load_id};
use super::{ArenaStage, Stage, Table};
use crate::heap::{NATIVE_OBJECT_LAYOUT as OBJECT, PlainPropertyStorage};

#[path = "object/layout.rs"]
mod layout;
#[path = "object/read.rs"]
mod read;
#[path = "object/walk.rs"]
mod walk;

pub use layout::arena_extras_layout;
pub(crate) use layout::{either_layout, formed_own_layout, own_layout, proved_arena_layout, proved_own_layout};
#[cfg(not(stencil_build))]
pub use read::concrete_own_read;
pub use read::{SlotOffsets, decode_narrow_through};
pub(crate) use read::{decode_narrow, read_slot, read_slot_at, read_slot_value};
use walk::{INSTANCEOF_WALK_LINKS, WALK_FAILS, WALK_HOLDS, WALK_UNDECIDED};
pub(crate) use walk::{instance_decision, instanceof_by_words, walk_prototypes_loop};
pub use walk::{proto_link, proto_object_record_id, walk_prototypes};

/// Bytes in a layout table entry's stride unit: a `Value` word of the layout table.
const LAYOUT_ENTRY_BYTES: u64 = 8;
/// Bits in a byte, for a narrow slot's byte offset.
const OBJECT_BYTE_BITS: u32 = 8;

/// The layout table's entries: a record's layout id names one by its index.
#[derive(Clone, Copy)]
struct Layouts;

impl Family for Layouts {
    const TABLE: Table = Table::Layouts;
    const STRIDE: u64 = LAYOUT_ENTRY_BYTES;
}

/// The object arena's records: an object's record id names one by its index.
#[derive(Clone, Copy)]
pub struct ObjectRecords;

impl Family for ObjectRecords {
    const TABLE: Table = Table::ObjectRecords;
    const STRIDE: u64 = OBJECT.record_size as u64;
    const CAPACITY: Option<usize> = Some(OBJECT.record_capacity);
}

impl ObjectRecords {
    /// A canonical direct handle is the family tag plus an in-range index.
    /// Unsigned subtraction rejects words below the tag by wrapping. The same
    /// difference then addresses the record, with no separate payload decode.
    /// Noncanonical handles miss here and retain the general edge's semantics.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn direct_id<S: Stage>(
        stage: &mut S,
        bits: S::Word,
        miss: S::Miss,
    ) -> Option<Id<S::Word, Self>> {
        let index = stage.add_imm(bits, crate::value::ValueLayout::DIRECT_OBJECT_TAG.wrapping_neg());
        let outside = stage.ugt_imm(index, (OBJECT.record_capacity - 1) as u64);
        let direct = stage.not(outside);
        stage.guard(direct, miss)?;
        Some(id_of_index(index))
    }
}

/// The extras arena's records: an object's extras id names one by its index.
#[derive(Clone, Copy)]
struct ExtrasRecords;

impl Family for ExtrasRecords {
    const TABLE: Table = Table::ExtrasRecords;
    const STRIDE: u64 = OBJECT.extras_record_size as u64;
}

/// The property arena's runs: a flat object's storage start names one by its index.
#[derive(Clone, Copy)]
struct PropertyValues;

impl Family for PropertyValues {
    const TABLE: Table = Table::PropertyValues;
    const STRIDE: u64 = OBJECT.property_value_size as u64;
}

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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn of(storage: Option<PlainPropertyStorage>, storage_len: usize) -> Self {
        match storage {
            Some(PlainPropertyStorage::PackedInline) => Self::Packed,
            Some(PlainPropertyStorage::Arena) => Self::Arena,
            None if storage_len <= OBJECT.inline_property_count => Self::Either,
            None => Self::Arena,
        }
    }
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn layout_entry<S: ArenaStage>(
    stage: &mut S,
    at: super::region::Access,
    record: S::Word,
) -> S::Word {
    load_id(stage, at, record, IdField::<Layouts>::at(OBJECT.layout_offset)).resolve(stage)
}

/// The record's header word at `offset` in its layout's entry (`OBJECT.meta_offset`,
/// `OBJECT.auxiliary_offset`), its layout id read as `at`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn header_u32<S: ArenaStage>(
    stage: &mut S,
    at: super::region::Access,
    record: S::Word,
    offset: usize,
) -> S::Word {
    let entry = layout_entry(stage, at, record);
    stage.load_u32(Region::HeapMeta.readonly(), entry, offset as i32)
}

/// The record's inline-storage flag (`Object::meta`), true where its values are inline.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn inline_storage<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Cond {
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn has_extras<S: Stage>(stage: &mut S, payload: S::Word) -> S::Cond {
    let tag = stage.and_imm(payload, OBJECT.extras_tag_mask);
    stage.eq_imm(tag, OBJECT.extras_tag)
}

/// Whether an object's payload word holds plain storage, no extras: `has_extras` negated.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn plain_payload<S: Stage>(stage: &mut S, payload: S::Word) -> S::Cond {
    let tag = stage.and_imm(payload, OBJECT.extras_tag_mask);
    stage.ne_imm(tag, OBJECT.extras_tag)
}

/// The extras record an object's payload word names, once `has_extras` holds: the extras arena's
/// base plus the record id's low half times the record size (`staged::object_extras`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn extras_record<S: ArenaStage>(stage: &mut S, payload: S::Word) -> S::Word {
    id_of_bits::<_, ExtrasRecords>(stage, payload).resolve(stage)
}

/// The record's exact shape as every cache records it (`Object::exact_shape`): its auxiliary
/// word without the storage-form bits (`storage_form`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn exact_shape<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Word {
    let word = aux_word(stage, record);
    recorded_shape(stage, word)
}

/// The record's shape as a field cache entry records it (`Object::exact_shape`): its auxiliary
/// word without `object_encoding::ENTRY_UNSHAPED_BITS`. A read through an entry compares this; a
/// store compares `exact_shape`, which keeps the constant mark.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn entry_shape<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Word {
    let word = aux_word(stage, record);
    stage.and_imm(
        word,
        u64::from(!super::object_encoding::ENTRY_UNSHAPED_BITS),
    )
}

/// The record's whole auxiliary word: its shape and storage-form bits (`recorded_shape`, `storage_form`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn aux_word<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Word {
    header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.auxiliary_offset,
    )
}

/// `exact_shape` of an auxiliary word already loaded.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn recorded_shape<S: Stage>(stage: &mut S, word: S::Word) -> S::Word {
    stage.and_imm(word, u64::from(!super::ic_read::UNSHAPED_BITS))
}

/// Whether the storage-form bit `bit` (`OBJECT.inline_form`, `OBJECT.extras_form`) is set in
/// the auxiliary word `word` loaded from a record. Every writer of the header's inline flag or
/// the payload's extras tag keeps these bits current (`Object::storage_form`), so a record's
/// word answers `inline_storage` and `has_extras` without loading the header or the payload.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn storage_form<S: Stage>(stage: &mut S, word: S::Word, bit: u32) -> S::Cond {
    let set = stage.and_imm(word, u64::from(bit));
    stage.ne_imm(set, 0u32)
}

/// The walk's answer for `value`: a direct object's chain, `fails` for a primitive, else undecided.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn instance_answer<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    target: S::Word,
) -> S::Word {
    let direct = super::value::is_kind(stage, value, super::value::Kind::DirectObject);
    stage.choose(
        direct,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let id = super::value::direct_object_id(stage, value);
            let record = object_record_at(stage, id);
            let (decided, holds) =
                stage.walk_prototypes(record, target, INSTANCEOF_WALK_LINKS);
            let (fails, holding, undecided) = (
                stage.constant(WALK_FAILS),
                stage.constant(WALK_HOLDS),
                stage.constant(WALK_UNDECIDED),
            );
            let answer = stage.select(holds, holding, fails);
            stage.select(decided, answer, undecided)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let heap = super::value::is_kind(stage, value, super::value::Kind::Heap);
            let immediate = stage.not(heap);
            let string = super::value::is_kind(stage, value, super::value::Kind::DirectString);
            let primitive = stage.any(immediate, string);
            let (fails, undecided) = (stage.constant(WALK_FAILS), stage.constant(WALK_UNDECIDED));
            stage.select(primitive, fails, undecided)
        },
    )
}

/// The address of object record `id`, resolved through the object arena's family.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn object_record_at<S: ArenaStage>(stage: &mut S, id: S::Word) -> S::Word {
    id_of_index::<_, ObjectRecords>(id).resolve(stage)
}

/// The id and address of the object record the direct object reference `bits` names; `miss` for
/// any other word, or where the VM has no table (zero).
/// The Cranelift projection of the same read is `ObjectRecord::prove`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn direct_object_record<S: ArenaStage>(
    stage: &mut S,
    bits: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let id = ObjectRecords::direct_id(stage, bits, miss)?;
    let present = family_base::<S, ObjectRecords>(stage);
    let present = stage.ne_imm(present, 0u32);
    stage.guard(present, miss)?;
    Some((id.index(), id.resolve(stage)))
}

/// The address of the first arena value of the run starting at `start`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn arena_run<S: ArenaStage>(stage: &mut S, start: S::Word) -> S::Word {
    let masked = stage.and_imm(start, u64::from(OBJECT.storage_start_mask));
    id_of_index::<_, PropertyValues>(masked).resolve(stage)
}

/// The slots of a plain object in `form`: packed in its payload or a run in the arena, the
/// inline flag decided by the stage, guarded, or left to the read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plain_slots<S: ArenaStage>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn either_flat<S: ArenaStage>(stage: &mut S, payload: S::Word, inline: S::Cond) -> S::Word {
    stage.choose(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| arena_run(stage, payload),
    )
}

/// The slots of a plain object whose inline flag left it `flat`, or packed. A flat object's run may be
/// narrow (`NARROW_RUN_TAG` beside its start): the interpreter reads it, a specializer leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn flat_slots<S: ArenaStage>(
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

/// Whether no reader in the dependency registry holds the values of the record at `record`,
/// whose payload a guard proved an extras word: its extras' element facts lack
/// `OBSERVED_VALUES_FACT` (`Object::observes_value_writes`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn values_unobserved<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Cond {
    let payload = payload_word(stage, record);
    let extras = extras_record(stage, payload);
    let facts = stage.load_u8(
        Region::Payload.mutable(),
        extras,
        OBJECT.extras_element_facts_offset as i32,
    );
    let observed = stage.and_imm(facts, u64::from(OBJECT.observed_values_fact));
    stage.eq_imm(observed, 0u32)
}

/// The payload word of the record at `record` (`Object::payload`), read where a layout needs it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn payload_word<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    )
}

/// The address of value zero of the wide run a plain object's `payload` word names outside
/// inline storage: `None` (leaving at `miss`) for a narrow run, whose words are halves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn flat_run<S: ArenaStage>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn narrow_run<S: Stage>(stage: &mut S, payload: S::Word) -> S::Cond {
    let tag = stage.and_imm(payload, OBJECT.narrow_run_tag);
    stage.ne_imm(tag, 0u32)
}
