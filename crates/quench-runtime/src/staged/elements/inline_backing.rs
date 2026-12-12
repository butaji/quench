//! Inline and encoded backing element helpers for `staged::elements`.

use super::*;

#[inline(always)]
pub(super) fn inline_array_element<S: Stage>(
    stage: &mut S,
    object: S::Word,
    index: S::Word,
    upper_words: Option<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{DENSE_ORIGIN_ONE_SHIFT, NATIVE_OBJECT_LAYOUT as OBJECT};
    let aux = super::super::object::aux_word(stage, object);
    let shifted = stage.shr_imm(aux, DENSE_ORIGIN_ONE_SHIFT);
    let origin = stage.and_imm(shifted, 1u32);
    let slot = stage.sub(index, origin);
    let limit = stage.constant(OBJECT.inline_property_count as u64);
    let in_bounds = stage.ult(slot, limit);
    stage.guard(in_bounds, miss)?;
    let offset = stage.mul_imm(slot, std::mem::size_of::<u32>() as u64);
    let address = stage.add(object, offset);
    let narrow = stage.load_u32(Region::Payload.mutable(), address, OBJECT.payload_offset as i32);
    let value = match upper_words {
        Some(table) => super::super::object::decode_narrow_through(stage, narrow, table),
        None => super::super::object::decode_narrow(stage, narrow),
    };
    let present = stage.ne_imm(value, crate::Value::DELETED.to_bits());
    stage.choose_leaving(
        present,
        #[inline(always)]
        |_| Some(value),
        #[inline(always)]
        |stage| empty_inline_slot_value(stage, object, aux, miss),
    )
}

#[inline(always)]
fn empty_inline_slot_value<S: Stage>(
    stage: &mut S,
    object: S::Word,
    aux: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{DENSE_ORIGIN_ONE_SHIFT, NATIVE_OBJECT_LAYOUT as OBJECT};
    let dense_origin_one = 1u32 << DENSE_ORIGIN_ONE_SHIFT;
    let bad_aux = stage.and_imm(aux, u64::from(!(OBJECT.inline_form | dense_origin_one)));
    let plain_aux = stage.eq_imm(bad_aux, 0u64);
    stage.guard(plain_aux, miss)?;
    let proto = super::super::object::proto_link(stage, object);
    let null_proto = stage.eq_imm(proto, u64::from(OBJECT.proto_mask));
    stage.guard(null_proto, miss)?;
    Some(stage.constant(crate::Value::UNDEFINED.to_bits()))
}

#[inline(always)]
pub(super) fn double_with_origin<S: Stage>(
    stage: &mut S,
    values: S::Word,
    slot: S::Word,
    origin: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let one_based = stage.ne_imm(origin, 0u32);
    stage.choose_leaving(
        one_based,
        #[inline(always)]
        |stage| {
            let word = loaded_element(stage, values, slot).1;
            let present = stage.ne_imm(word, crate::Value::DELETED.to_bits());
            stage.guard(present, miss)?;
            Some(word)
        },
        #[inline(always)]
        |stage| double_element(stage, values, slot, miss),
    )
}

#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
pub(super) fn encoded_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{DOUBLE_LEN, LEN_FLAGS_MASK, ORIGIN_ONE_SHIFT};
    let shifted = stage.shr_imm(length, ORIGIN_ONE_SHIFT);
    let origin = stage.and_imm(shifted, 1u32);
    let slot = stage.sub(index, origin);
    let count = stage.and_imm(length, u64::from(!LEN_FLAGS_MASK));
    let in_bounds = stage.ult(slot, count);
    stage.guard(in_bounds, miss)?;
    let flag = stage.and_imm(length, u64::from(DOUBLE_LEN));
    let double = stage.ne_imm(flag, 0u32);
    stage.choose_leaving(
        double,
        #[inline(always)]
        |stage| double_with_origin(stage, values, slot, origin, miss),
        #[inline(always)]
        |stage| narrow_or_wide_element(stage, values, length, slot, miss),
    )
}

#[inline(always)]
fn narrow_or_wide_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    slot: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let flag = stage.and_imm(length, u64::from(crate::heap::NARROW_LEN));
    let narrow = stage.ne_imm(flag, 0u32);
    let value = stage.choose(
        narrow,
        #[inline(always)]
        |stage| {
            let offset = stage.uextend32(slot);
            let offset = stage.mul_imm(offset, std::mem::size_of::<u32>() as u64);
            let address = stage.add(values, offset);
            let narrow = stage.load_u32(Region::Elements.mutable(), address, 0);
            super::super::object::decode_narrow(stage, narrow)
        },
        #[inline(always)]
        |stage| loaded_element(stage, values, slot).1,
    );
    let present = stage.ne_imm(value, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    Some(value)
}

/// Validates and decodes an inline array's target slot (`index - origin < 2`, extensible/unfrozen,
/// plain aux without metadata/exotic bits, and defined for 1-based origins).
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn inline_store_slot<S: super::super::NumericStage>(
    stage: &mut S,
    object: S::Word,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{DENSE_ORIGIN_ONE_SHIFT, NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let meta = super::super::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        object,
        OBJECT.meta_offset,
    );
    let barred = stage.and_imm(meta, u64::from(ARRAY.integrity_mask));
    let extensible = stage.eq_imm(barred, 0u32);
    stage.guard(extensible, miss)?;
    let aux = super::super::object::aux_word(stage, object);
    let dense_origin_one = 1u32 << DENSE_ORIGIN_ONE_SHIFT;
    let bad_aux = stage.and_imm(aux, u64::from(!(OBJECT.inline_form | dense_origin_one)));
    let plain_aux = stage.eq_imm(bad_aux, 0u64);
    stage.guard(plain_aux, miss)?;
    let shifted = stage.shr_imm(aux, DENSE_ORIGIN_ONE_SHIFT);
    let origin = stage.and_imm(shifted, 1u32);
    let zero_origin = stage.eq_imm(origin, 0u32);
    let defined = stage.ne_imm(value, crate::Value::UNDEFINED.to_bits());
    let valid_val = stage.either(zero_origin, defined);
    stage.guard(valid_val, miss)?;
    let slot = stage.sub(index, origin);
    let limit = stage.constant(OBJECT.inline_property_count as u64);
    let in_bounds = stage.ult(slot, limit);
    stage.guard(in_bounds, miss)?;
    Some(slot)
}

/// Stores `value` into an inline element array (`OBJECT_ARRAY | OBJECT_INLINE_STORAGE`) at `index`
/// when narrow-encodable and within `INLINE_PROPERTY_COUNT` slots; checks prototype chain when
/// filling an empty (`DELETED`) slot.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
pub(super) fn store_inline_element<S: super::super::NumericStage>(
    stage: &mut S,
    object: S::Word,
    chain: S::Word,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let slot = inline_store_slot(stage, object, index, value, miss)?;
    let narrow = super::super::narrow::narrow_form(stage, value, crate::typed_ir::Type::ANY);
    let narrow = super::super::narrow::storable_form(stage, narrow, miss)?;
    let offset = stage.mul_imm(slot, std::mem::size_of::<u32>() as u64);
    let address = stage.add(object, offset);
    let old = stage.load_u32(Region::Payload.mutable(), address, OBJECT.payload_offset as i32);
    let new_slot = stage.eq_imm(old, super::super::narrow::DELETED_NARROW);
    let narrow = stage.choose_leaving(
        new_slot,
        #[inline(always)]
        |stage| super::write::index_free_proto(stage, object, chain, miss).map(|()| narrow),
        #[inline(always)]
        |_| Some(narrow),
    )?;
    stage.store_u32(Region::Payload.mutable(), address, OBJECT.payload_offset as i32, narrow);
    Some(())
}
