//! Lua sequence length (`#s`, `#t`) for plain strings and unhooked 1-based arrays without holes.

use super::super::proof::ArrayRecord;
use super::super::region::Region;
use super::super::value::{Kind, is_kind};
use super::super::{ArenaStage, Stage, value_encoding};
use super::{backing, header_count, header_origin};

/// Lua `#value` for a direct flat/rope string or an unhooked 1-based array with no named
/// properties, no extras and no hole at its border; any other value leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn sequence_length<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let string = is_kind(stage, value, Kind::DirectString);
    stage.choose_leaving(
        string,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| super::super::string_length::string_length(stage, value, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| array_sequence_length(stage, value, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn array_sequence_length<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let edge = quench_facts::fact_edge::FactEdge::core_check_debt();
    let array = ArrayRecord::guard(stage, value, miss, &edge)?;
    let object = array.object(stage);
    let inline = super::super::object::inline_storage(stage, object);
    stage.choose_leaving(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| inline_sequence_length(stage, object, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| backed_sequence_length(stage, array, object, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn guard_null_proto<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let proto = super::super::object::proto_link(stage, object);
    let null_proto = stage.eq_imm(proto, u64::from(crate::heap::NATIVE_OBJECT_LAYOUT.proto_mask));
    stage.guard(null_proto, miss)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn inline_sequence_length<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{NATIVE_OBJECT_LAYOUT as OBJECT, Origin};
    let aux = super::super::object::aux_word(stage, object);
    let plain_one_based = stage.eq_imm(aux, u64::from(OBJECT.inline_form | Origin::One.aux_bits()));
    stage.guard(plain_one_based, miss)?;
    guard_null_proto(stage, object, miss)?;
    let slot0 = stage.load_u32(Region::Payload.mutable(), object, OBJECT.payload_offset as i32);
    let slot1 = stage.load_u32(
        Region::Payload.mutable(),
        object,
        (OBJECT.payload_offset + core::mem::size_of::<u32>()) as i32,
    );
    let deleted = u64::from(value_encoding::DELETED_NARROW);
    let has1 = stage.ne_imm(slot1, deleted);
    let has0 = stage.ne_imm(slot0, deleted);
    let c0 = stage.constant(value_encoding::int_bits(0));
    let c1 = stage.constant(value_encoding::int_bits(1));
    let c2 = stage.constant(value_encoding::int_bits(
        quench_layout::object_encoding::INLINE_PROPERTY_COUNT as i32,
    ));
    let low = stage.select(has0, c1, c0);
    Some(stage.select(has1, c2, low))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn backed_sequence_length<S: ArenaStage>(
    stage: &mut S,
    array: ArrayRecord<S::Word>,
    object: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let shape = super::super::object::exact_shape(stage, object);
    let unnamed = stage.eq_imm(shape, 0u32);
    stage.guard(unnamed, miss)?;
    guard_null_proto(stage, object, miss)?;
    let header = backing::array_header(stage, array.record(), miss)?;
    let (values, length) = backing::header_backing(stage, header);
    let origin = header_origin(stage, length);
    let one_based = stage.eq_imm(origin, 1u32);
    stage.guard(one_based, miss)?;
    let count = header_count(stage, length);
    let empty = stage.eq_imm(count, 0u32);
    stage.choose_leaving(
        empty,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| Some(stage.constant(value_encoding::int_bits(0))),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| nonempty_backed_length(stage, values, length, count, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn nonempty_backed_length<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    count: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let one = stage.constant(1);
    let last = stage.sub(count, one);
    let narrow_flag = stage.and_imm(length, u64::from(crate::heap::NARROW_LEN));
    let narrow = stage.ne_imm(narrow_flag, 0u32);
    stage.choose_leaving(
        narrow,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let offset = stage.uextend32(last);
            let offset = stage.mul_imm(offset, core::mem::size_of::<u32>() as u64);
            let address = stage.add(values, offset);
            let word = stage.load_u32(Region::Elements.mutable(), address, 0);
            let present = stage.ne_imm(word, u64::from(value_encoding::DELETED_NARROW));
            stage.guard(present, miss)?;
            Some(length)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            super::present_element(stage, values, last, miss)?;
            Some(length)
        },
    )?;
    backing::tagged_length(stage, length, miss)
}
