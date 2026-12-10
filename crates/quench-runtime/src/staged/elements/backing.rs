//! A dense array's backing as an access reaches it from the array record: its header, its values
//! and its length, the proofs that make it writable, and the element reads through it.

use super::*;

/// A dense array's backing as an access reaches it from the array value: the record, the
/// backing's header, its first value and its length.
#[derive(Clone, Copy)]
pub struct Backing<W> {
    pub(crate) record: W,
    pub(crate) header: W,
    pub values: W,
    pub length: W,
}

/// The backing of the direct array `base` among the array records at `record_base`: `None`
/// (leaving at `miss`) for any other value, or before the first array record exists
/// (`record_base` zero), or for a narrow or double backing (`ENCODED_LEN`).
#[inline(always)]
pub fn array_backing<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    let backing = flagged_backing(stage, record_base, base, miss)?;
    // A narrow or double backing (`ArrayElements::is_encoded`) flags one of its length's top
    // two bits: it misses.
    let encoded = stage.ugt_imm(backing.length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    let wide = stage.not(encoded);
    stage.guard(wide, miss)?;
    Some(backing)
}

#[inline(always)]
fn guarded_array_record<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let edge = super::super::FactEdge::core_check_debt();
    Some(super::super::proof::ArrayRecord::guard(stage, record_base, base, miss, &edge)?.record())
}

/// Element `index` of the direct array `base` (among the array records at `record_base`) of any
/// backing or inline storage: a wide one's value, a double one's Number (`double_element`), or a
/// narrow one's, decoded through the upper-word table at `upper_words` (`object::decode_narrow_through`);
/// `None` (leaving at `miss`) past the backing's end or at a hole.
#[inline(always)]
pub(crate) fn record_element<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    index: S::Word,
    upper_words: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let record = guarded_array_record(stage, record_base, base, miss)?;
    let object = stage.add_imm(record, crate::heap::NATIVE_ARRAY_LAYOUT.object_offset as u64);
    let inline = super::super::object::inline_storage(stage, object);
    stage.choose_leaving(
        inline,
        #[inline(always)]
        |stage| inline_backing::inline_array_element(stage, object, index, Some(upper_words), miss),
        #[inline(always)]
        |stage| {
            let backing = record_backing(stage, record);
            backing_element(stage, backing, index, upper_words, miss)
        },
    )
}

/// `record_element` past the backing's loads (`flagged_backing`).
#[inline(always)]
fn backing_element<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    index: S::Word,
    upper_words: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{DOUBLE_LEN, LEN_FLAGS_MASK, ORIGIN_ONE_SHIFT};
    let shifted = stage.shr_imm(backing.length, ORIGIN_ONE_SHIFT);
    let origin = stage.and_imm(shifted, 1u32);
    let slot = stage.sub(index, origin);
    let length = stage.and_imm(backing.length, u64::from(!LEN_FLAGS_MASK));
    let in_bounds = stage.ult(slot, length);
    stage.guard(in_bounds, miss)?;
    let flag = stage.and_imm(backing.length, u64::from(DOUBLE_LEN));
    let double = stage.ne_imm(flag, 0u32);
    stage.choose_leaving(
        double,
        #[inline(always)]
        |stage| inline_backing::double_with_origin(stage, backing.values, slot, origin, miss),
        #[inline(always)]
        |stage| narrow_backing_element(stage, backing, slot, upper_words, miss),
    )
}

/// `backing_element` of a narrow backing (`ArrayElements::is_narrow`): the element decoded through
/// the upper-word table, a hole leaving at `miss`. Out of line, so the wide and double reads stay
/// inline.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn narrow_backing_element<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    index: S::Word,
    upper_words: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::NARROW_LEN;
    let flag = stage.and_imm(backing.length, u64::from(NARROW_LEN));
    let narrow = stage.ne_imm(flag, 0u32);
    let value = stage.choose(
        narrow,
        #[inline(always)]
        |stage| {
            let offset = stage.mul_imm(index, std::mem::size_of::<u32>() as u64);
            let address = stage.add(backing.values, offset);
            let narrow = stage.load_u32(Region::Elements.mutable(), address, 0);
            super::super::object::decode_narrow_through(stage, narrow, upper_words)
        },
        #[inline(always)]
        |stage| loaded_element(stage, backing.values, index).1,
    );
    let present = stage.ne_imm(value, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    Some(value)
}

/// Element `index` of the direct array `base` among the array records at `record_base`, of any
/// backing or inline storage: a wide one's value, a double backing's Number (`Stage::box_number`, canonical)
/// or a narrow backing's/inline element's value decoded (`object::decode_narrow`); `None` (leaving at `miss`)
/// for any other base, past the elements or at a hole.
#[inline(always)]
pub(crate) fn any_backing_element<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{ENCODED_LEN, LEN_FLAGS_MASK, NATIVE_ARRAY_LAYOUT as ARRAY, ORIGIN_ONE_SHIFT};
    let record = guarded_array_record(stage, record_base, base, miss)?;
    let object = stage.add_imm(record, ARRAY.object_offset as u64);
    let inline = super::super::object::inline_storage(stage, object);
    stage.choose_leaving(
        inline,
        #[inline(always)]
        |stage| inline_backing::inline_array_element(stage, object, index, None, miss),
        #[inline(always)]
        |stage| {
            let Backing { values, length, .. } = record_backing(stage, record);
            let flags = stage.and_imm(length, u64::from(ENCODED_LEN));
            let encoded = stage.ne_imm(flags, 0u32);
            stage.choose_leaving(
                encoded,
                #[inline(always)]
                |stage| inline_backing::encoded_element(stage, values, length, index, miss),
                #[inline(always)]
                |stage| {
                    let shifted = stage.shr_imm(length, ORIGIN_ONE_SHIFT);
                    let origin = stage.and_imm(shifted, 1u32);
                    let slot = stage.sub(index, origin);
                    let count = stage.and_imm(length, u64::from(!LEN_FLAGS_MASK));
                    dense_element(stage, values, count, slot, miss).map(|(_, value)| value)
                },
            )
        },
    )
}

/// `array_backing` up to the length load: the backing with its length word's flags
/// (`ENCODED_LEN`) left in. Declines inline element arrays (`OBJECT_INLINE_STORAGE`).
#[inline(always)]
pub(super) fn flagged_backing<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let record = guarded_array_record(stage, record_base, base, miss)?;
    let object = stage.add_imm(record, ARRAY.object_offset as u64);
    let inline = super::super::object::inline_storage(stage, object);
    let backed = stage.not(inline);
    stage.guard(backed, miss)?;
    Some(record_backing(stage, record))
}

/// Proves `base` a direct array (among the array records at `record_base`) of no named property (the
/// empty shape, as `Heap::alloc_array` makes one) whose prototype's link is `link`, else leaves at
/// `miss`: a member read by name of it is its prototype's (`GlobalRead::NativeMember`'s `array_link`).
#[inline(always)]
pub fn plain_array_of<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    link: u32,
    miss: S::Miss,
) -> Option<()> {
    let edge = super::super::FactEdge::core_check_debt();
    let record =
        super::super::proof::ArrayRecord::guard(stage, record_base, base, miss, &edge)?.record();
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

/// Proves `base` a Map or Set (a direct collection), whose records are at `record_base`, of exact
/// shape `shape` and prototype link `link`, else leaves at `miss`: a member read by name of it is
/// then that prototype's, where the shape holds no member of the name. `layout` is the record's
/// (`heap::NATIVE_COLLECTION_LAYOUT`).
#[inline(always)]
pub fn collection_of<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    layout: CollectionLayout,
    (shape, link): (u32, u32),
    miss: S::Miss,
) -> Option<()> {
    let is_collection = super::super::value::is_direct_collection(stage, base);
    stage.guard(is_collection, miss)?;
    let present = stage.ne_imm(record_base, 0u32);
    stage.guard(present, miss)?;
    let index = stage.and_imm(base, u64::from(u32::MAX));
    let offset = stage.mul_imm(index, layout.record_size as u64);
    let record = stage.add(record_base, offset);
    let object = stage.add_imm(record, layout.object_offset as u64);
    let exact = super::super::object::exact_shape(stage, object);
    let shaped = stage.eq_imm(exact, u64::from(shape));
    stage.guard(shaped, miss)?;
    let prototype = super::super::object::proto_link(stage, object);
    let linked = stage.eq_imm(prototype, u64::from(link));
    stage.guard(linked, miss)
}

/// The record of the direct array `base`, which the caller proved one, among the array records at
/// `record_base`, which it proved present: the record's address is its index, `base`'s low half,
/// times the record size past `record_base`.
#[inline(always)]
pub fn array_record<S: Stage>(stage: &mut S, record_base: S::Word, base: S::Word) -> S::Word {
    let index = stage.and_imm(base, u64::from(u32::MAX));
    let offset = stage.mul_imm(index, crate::heap::NATIVE_ARRAY_LAYOUT.record_size as u64);
    stage.add(record_base, offset)
}

/// The backing of the array record `record`: its header is one load (`array_header`), its
/// length word another, a narrow or double backing's flags (`ENCODED_LEN`) left in.
#[inline(always)]
pub fn record_backing<S: Stage>(stage: &mut S, record: S::Word) -> Backing<S::Word> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let header = array_header(stage, record);
    let length = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ARRAY.header_length_offset as i32,
    );
    let values = stage.add_imm(header, ARRAY.header_values_offset as u64);
    Backing {
        record,
        header,
        values,
        length,
    }
}

/// The backing's header of the array record at `record`. Without extras, the record's object
/// keeps the header pointer as its payload word; with extras (an array with named properties,
/// a prototype, sparse or arguments facts), the word points at them and they hold it.
#[inline(always)]
pub(crate) fn array_header<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let word = stage.load_u64(
        Region::Payload.mutable(),
        record,
        (ARRAY.elements_offset + ARRAY.elements_header_offset) as i32,
    );
    let extras = super::super::object::has_extras(stage, word);
    stage.choose(
        extras,
        #[inline(always)]
        |stage| {
            let extras = super::super::object::extras_pointer(stage, word);
            stage.load_u64(
                Region::Payload.mutable(),
                extras,
                (ARRAY.extras_elements_offset + ARRAY.elements_header_offset) as i32,
            )
        },
        #[inline(always)] |_| word,
    )
}

/// `flagged_backing` and `writable_backing` in one: the array's payload word is proved plain (no
/// extras) first, so it is the backing's header with no choice between the two words
/// (`array_header`), and the plain test is made once. The length word keeps its form's flags.
#[inline(always)]
pub(super) fn writable_array_backing<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    miss: S::Miss,
) -> Option<Backing<S::Word>> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let edge = super::super::FactEdge::core_check_debt();
    let proved = super::super::proof::ArrayRecord::guard(stage, record_base, base, miss, &edge)?;
    let (record, header) = (proved.record(), proved.plain_header(stage, miss, &edge)?);
    // The length word keeps its flags: `prove_view` reads the backing's form from them.
    let length = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ARRAY.header_length_offset as i32,
    );
    owned_unfrozen(stage, record, header, miss)?;
    let values = stage.add_imm(header, ARRAY.header_values_offset as u64);
    Some(Backing {
        record,
        header,
        values,
        length,
    })
}

/// The owner and frozen proofs of `writable_array_backing`: the backing's elements are owned by
/// its array alone, and the array's meta word holds no frozen bit.
#[inline(always)]
fn owned_unfrozen<S: Stage>(
    stage: &mut S,
    record: S::Word,
    header: S::Word,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let owners = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ARRAY.header_owners_offset as i32,
    );
    let unique = stage.eq_imm(owners, 1u32);
    stage.guard(unique, miss)?;
    let object = stage.add_imm(record, ARRAY.object_offset as u64);
    let meta = super::super::object::header_u32(
        stage,
        Region::Records.mutable(),
        object,
        OBJECT.meta_offset,
    );
    let held = stage.and_imm(meta, u64::from(ARRAY.frozen_mask));
    let clear = stage.eq_imm(held, 0u32);
    stage.guard(clear, miss)
}

/// `backing` as an in-place replacement needs it: its elements owned by this array alone, the
/// array not frozen and without extras (indexed descriptors, an arguments map, sparse
/// elements or a prototype watch), as `Vm::try_replace_record_element` requires. `None`
/// leaves at `miss`.
#[inline(always)]
pub fn writable_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    unbarred_backing(stage, backing, ARRAY.frozen_mask, miss)
}

/// `writable_backing` of an array that is also extensible, which a change of its length
/// (`push`, `pop`) needs: `Object::holds_ordinary_elements`' integrity bits are all clear.
#[inline(always)]
pub(crate) fn resizable_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    unbarred_backing(stage, backing, ARRAY.integrity_mask, miss)
}

/// `backing` unshared, plain, and with none of the meta bits `barred`.
#[inline(always)]
fn unbarred_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    barred: u32,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let owners = stage.load_u32(
        Region::Elements.mutable(),
        backing.header,
        ARRAY.header_owners_offset as i32,
    );
    let unique = stage.eq_imm(owners, 1u32);
    stage.guard(unique, miss)?;
    let object = stage.add_imm(backing.record, ARRAY.object_offset as u64);
    let meta = super::super::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        object,
        OBJECT.meta_offset,
    );
    let held = stage.and_imm(meta, u64::from(barred));
    let clear = stage.eq_imm(held, 0u32);
    stage.guard(clear, miss)?;
    // Without extras, this word is the backing's header (`array_header`).
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        backing.record,
        (ARRAY.object_offset + OBJECT.payload_offset) as i32,
    );
    let plain = super::super::object::plain_payload(stage, payload);
    stage.guard(plain, miss)
}

/// The `length` of the direct array `base` as the int32 word it reads as: its dense backing's
/// count, of any form, which an array without extras (an arguments object, sparse elements) has
/// as its length. `None` (leaving at `miss`) for any other value, an array with extras, or a
/// length past int32.
#[inline(always)]
pub fn array_length<S: Stage>(
    stage: &mut S,
    record_base: S::Word,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    // Only an array without extras takes this read (`ArrayRecord::plain_header`).
    let edge = super::super::FactEdge::core_check_debt();
    let header = super::super::proof::ArrayRecord::guard(stage, record_base, base, miss, &edge)?
        .plain_header(stage, miss, &edge)?;
    let length = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ARRAY.header_length_offset as i32,
    );
    // A narrow or double backing flags its length's top bits (capacities stay below them): the
    // count is the word without them, as the interpreter reads it.
    let length = stage.and_imm(length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    super::super::value::length_value(stage, length, miss)
}
