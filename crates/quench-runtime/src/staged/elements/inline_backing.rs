//! Inline and encoded backing element helpers for `staged::elements`.

use super::*;
use crate::staged::ArenaStage;

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn inline_array_element<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    index: S::Word,
    upper_words: Option<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{NATIVE_OBJECT_LAYOUT as OBJECT, Origin};
    let aux = super::super::object::aux_word(stage, object);
    let shifted = stage.shr_imm(aux, const { Origin::aux_shift() });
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |_| Some(value),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| empty_inline_slot_value(stage, object, aux, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn empty_inline_slot_value<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    aux: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{NATIVE_OBJECT_LAYOUT as OBJECT, Origin};
    let dense_origin_one = const { Origin::One.aux_bits() };
    let bad_aux = stage.and_imm(aux, u64::from(!(OBJECT.inline_form | dense_origin_one)));
    let plain_aux = stage.eq_imm(bad_aux, 0u64);
    stage.guard(plain_aux, miss)?;
    let proto = super::super::object::proto_link(stage, object);
    let null_proto = stage.eq_imm(proto, u64::from(OBJECT.proto_mask));
    stage.guard(null_proto, miss)?;
    Some(stage.constant(crate::Value::UNDEFINED.to_bits()))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let word = loaded_element(stage, values, slot).1;
            let present = stage.ne_imm(word, crate::Value::DELETED.to_bits());
            stage.guard(present, miss)?;
            Some(word)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| double_element(stage, values, slot, miss),
    )
}

/// Every backing shares the same origin and bounds. Keep the format choice
/// in the row so a wide read need not materialize the whole arena snapshot
/// for a possible call to the other decoders.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn backed_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::DOUBLE_LEN;
    let (count, origin) = length_and_origin(stage, length);
    let slot = stage.sub(index, origin);
    let in_bounds = stage.ult(slot, count);
    stage.guard(in_bounds, miss)?;
    let flag = stage.and_imm(length, u64::from(DOUBLE_LEN));
    let double = stage.ne_imm(flag, 0u32);
    stage.choose_leaving(
        double,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| double_with_origin(stage, values, slot, origin, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| narrow_or_wide_element(stage, values, length, slot, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let offset = stage.uextend32(slot);
            let offset = stage.mul_imm(offset, std::mem::size_of::<u32>() as u64);
            let address = stage.add(values, offset);
            let narrow = stage.load_u32(Region::Elements.mutable(), address, 0);
            super::super::object::decode_narrow(stage, narrow)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| loaded_element(stage, values, slot).1,
    );
    let present = stage.ne_imm(value, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    Some(value)
}
