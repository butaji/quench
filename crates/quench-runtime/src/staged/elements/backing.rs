//! A dense array's backing as an access reaches it from the array record: its header, its values
//! and its length, the proofs that make it writable, and the element reads through it.

use super::*;
use crate::heap::ELEMENT_RUN_LEN_OFFSET;
use super::super::stage::{Family, id_of_bits};
use super::super::{ArenaStage, Table};

#[path = "backing/writes.rs"]
mod writes;
pub use writes::writable_backing;
pub(super) use writes::unbarred_record;
pub(crate) use writes::{object_writable_header, resizable_backing};

/// The array arena's records: a direct array's record id names one by its index.
#[derive(Clone, Copy)]
pub(crate) struct ArrayRecords;

impl Family for ArrayRecords {
    const TABLE: Table = Table::ArrayRecords;
    const STRIDE: u64 = crate::heap::NATIVE_ARRAY_LAYOUT.record_size as u64;
}

/// Plain payload, before the ownership and integrity checks.
#[derive(Clone, Copy)]
pub struct Plain;

/// Owned and extensible. Only the integrity edge can promote a plain backing.
#[derive(Clone, Copy)]
pub(crate) struct Resizable;

/// A dense array's backing as an access reaches it from the array value: the record, the
/// backing's header, its first value and its length.
#[derive(Clone, Copy)]
pub struct Backing<W, Permission = Plain> {
    permission: std::marker::PhantomData<Permission>,
    pub(super) record: W,
    pub(super) header: W,
    pub values: W,
    pub length: W,
}

/// The backing of the direct array `base` among the array records: `None` (leaving at `miss`) for
/// any other value, or for a narrow or double backing (`ENCODED_LEN`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn array_backing<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    let backing = flagged_backing(stage, base, miss)?;
    // A narrow or double backing (`ArrayElements::is_encoded`) flags one of its length's top
    // two bits: it misses.
    let encoded = stage.ugt_imm(backing.length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    let wide = stage.not(encoded);
    stage.guard(wide, miss)?;
    Some(backing)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn guarded_array_record<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let edge = quench_facts::fact_edge::FactEdge::core_check_debt();
    Some(super::super::proof::ArrayRecord::guard(stage, base, miss, &edge)?.record())
}

/// Element `index` of the indexed store of `base`, of any backing or inline storage: a direct
/// array's among the array records (inline or backed), or a direct object's (`object_header`). A wide backing's value, a double
/// backing's Number (`Stage::box_number`, canonical) or a narrow backing's/inline element's value
/// decoded (`object::decode_narrow`); `None` (leaving at `miss`) for any other base, past the
/// elements or at a hole.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn any_backing_element<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let is_array = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
    stage.choose_leaving(
        is_array,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| array_element(stage, base, index, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let header = object_header(stage, base, miss)?;
            let (values, length) = header_backing(stage, header);
            backed_element(stage, values, length, index, miss)
        },
    )
}

/// `any_backing_element` of the direct array `base`: its inline element or its backing's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn array_element<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let record = guarded_array_record(stage, base, miss)?;
    let object = stage.add_imm(record, ARRAY.object_offset as u64);
    let inline = super::super::object::inline_storage(stage, object);
    stage.choose_leaving(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| inline_backing::inline_array_element(stage, object, index, None, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let Backing { values, length, .. } = record_backing(stage, record, miss)?;
            backed_element(stage, values, length, index, miss)
        },
    )
}

/// Element `index` of the backing whose first value is `values` and whose flagged length word
/// is `length` (`ENCODED_LEN`, `Origin`): an encoded backing's decoded, a wide one's
/// at its slot past the origin.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn backed_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::ENCODED_LEN;
    let flags = stage.and_imm(length, u64::from(ENCODED_LEN));
    let encoded = stage.ne_imm(flags, 0u32);
    stage.choose_leaving(
        encoded,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| inline_backing::encoded_element(stage, values, length, index, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let (count, origin) = length_and_origin(stage, length);
            let slot = stage.sub(index, origin);
            dense_element(stage, values, count, slot, miss).map(|(_, value)| value)
        },
    )
}

/// `array_backing` up to the length load: the backing with its length word's flags
/// (`ENCODED_LEN`) left in. Declines inline element arrays (`OBJECT_INLINE_STORAGE`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn flagged_backing<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    let edge = quench_facts::fact_edge::FactEdge::core_check_debt();
    let array = super::super::proof::ArrayRecord::guard(stage, base, miss, &edge)?;
    let header = array.plain_header(stage, miss, &edge)?;
    Some(from_header(stage, array.record(), header))
}

/// The header of the indexed store of `base`: a direct array's among the array records
/// (`array_header`), or a direct object's, which its extras hold. Every object keeps its index keys there (`Object::elements`),
/// so one read serves both families; an object without extras holds no element and leaves at
/// `miss`, as does any other value.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn indexed_header<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    // The array arm is `flagged_backing`'s proof: one direct-array guard for every reader.
    let is_array = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
    stage.choose_leaving(
        is_array,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| Some(flagged_backing(stage, base, miss)?.header),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| object_header(stage, base, miss),
    )
}

/// The header of the direct object `base`'s indexed store, in its extras (`ExtrasRecord::elements`,
/// as an element run); `None` (leaving at `miss`) for any other value or an object without extras.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn object_header<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let (_, record) = super::super::object::direct_object_record(stage, base, miss)?;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let extras = super::super::object::has_extras(stage, payload);
    stage.guard(extras, miss)?;
    let extras = super::super::object::extras_record(stage, payload);
    let run = extras_run(stage, extras);
    Some(element_run(stage, run))
}

/// The first value and the flagged length word (`ENCODED_LEN`) of `base`'s indexed store
/// (`indexed_header`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn indexed_backing<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let header = indexed_header(stage, base, miss)?;
    Some(header_backing(stage, header))
}

/// The first value and the flagged length word of the backing whose header is `header`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn header_backing<S: Stage>(stage: &mut S, header: S::Word) -> (S::Word, S::Word) {
    let length = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ELEMENT_RUN_LEN_OFFSET as i32,
    );
    (first_value(stage, header), length)
}

/// Proves `base` a direct array (among the array records) of no named property (the
/// empty shape, as `Heap::alloc_array` makes one) whose prototype's link is `link`, else leaves at
/// `miss`: a member read by name of it is its prototype's (`GlobalRead::NativeMember`'s `array_link`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn plain_array_of<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    link: u32,
    miss: S::Miss,
) -> Option<()> {
    let record = guarded_array_record(stage, base, miss)?;
    let object = stage.add_imm(
        record,
        crate::heap::NATIVE_ARRAY_LAYOUT.object_offset as u64,
    );
    let shape = super::super::object::exact_shape(stage, object);
    let unnamed = stage.eq_imm(shape, 0u32);
    stage.guard(unnamed, miss)?;
    let prototype = super::super::object::proto_link(stage, object);
    let linked = stage.eq_imm(prototype, u64::from(link));
    stage.guard(linked, miss)
}

/// A Map or Set record's size and where its object part starts.
#[derive(Clone, Copy)]
pub struct CollectionLayout {
    pub record_size: usize,
    pub object_offset: usize,
}

/// The record of the direct array `base`, which the caller proved one, among the array records: the
/// record's address is its id, `base`'s low half, resolved through the array records' family.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn array_record<S: ArenaStage>(stage: &mut S, base: S::Word) -> S::Word {
    id_of_bits::<S, ArrayRecords>(stage, base).resolve(stage)
}

/// The backing of the array record `record`: its header is one load (`array_header`), its
/// length word another, a narrow or double backing's flags (`ENCODED_LEN`) left in.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn record_backing<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    let header = array_header(stage, record, miss)?;
    Some(from_header(stage, record, header))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn from_header<S: Stage>(stage: &mut S, record: S::Word, header: S::Word) -> Backing<S::Word> {
    let (values, length) = header_backing(stage, header);
    Backing {
        permission: std::marker::PhantomData,
        record,
        header,
        values,
        length,
    }
}

/// The header of the array record at `record`'s element run: its object's payload word names it,
/// where the word is plain. An array with extras (named properties, a prototype, sparse or arguments
/// facts) leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn array_header<S: ArenaStage>(stage: &mut S, record: S::Word, miss: S::Miss) -> Option<S::Word> {
    let word = plain_run(stage, record, miss)?;
    let run = id_of_bits::<_, ElementRuns>(stage, word);
    Some(element_run(stage, run))
}

/// A span already holds the resolved values. Only the payload tag remains live.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn plain_run<S: Stage>(stage: &mut S, record: S::Word, miss: S::Miss) -> Option<S::Word> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let word = stage.load_u64(
        Region::Payload.mutable(),
        record,
        ARRAY.elements_offset as i32,
    );
    let plain = super::super::object::plain_payload(stage, word);
    stage.guard(plain, miss)?;
    Some(word)
}

/// `flagged_backing` and `writable_backing` in one: the array's payload word is proved plain (no
/// extras) first, so it is the backing's header with no choice between the two words
/// (`array_header`), and the plain test is made once. The length word keeps its form's flags.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn writable_array_backing<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    let backing = flagged_backing(stage, base, miss)?;
    writable_backing(stage, backing, miss)?;
    Some(backing)
}

/// The `length` of the direct array `base` as the int32 word it reads as: its dense backing's
/// count, of any form, which an array without extras (an arguments object, sparse elements) has
/// as its length. `None` (leaving at `miss`) for any other value, an array with extras, or a
/// length past int32.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn array_length<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let length = flagged_backing(stage, base, miss)?.length;
    // A narrow or double backing flags its length's top bits (capacities stay below them): the
    // count is the word without them, as the interpreter reads it.
    let length = stage.and_imm(length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    super::super::value::length_value(stage, length, miss)
}
