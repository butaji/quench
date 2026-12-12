//! Dense array writes: element replacement with the backing's count of others kept, appends into
//! room, and the fills of holes a store may make in place.

use super::backing::{Backing, guarded_array_record, record_backing, resizable_backing};
use super::view::wide_or_double;
use super::*;

/// Replaces the present element `index` of the dense backing at `values`, which held
/// `old`, with `value`: the backing's count of values that are no int32 (its others) follows
/// the write, and a count native code made unknown (`OTHERS_UNKNOWN`) stays unknown. The
/// count subtracts first, so an exact count never overflows on the way.
#[inline(always)]
pub fn replace_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    address: S::Word,
    old: S::Word,
    value: S::Word,
) {
    let others = stage.load_u32(
        Region::Elements.mutable(),
        values,
        crate::heap::OTHERS_FROM_VALUES,
    );
    let (added, removed) = (other(stage, value), other(stage, old));
    let others = recount(stage, others, added, removed);
    stage.store_u32(
        Region::Elements.mutable(),
        values,
        crate::heap::OTHERS_FROM_VALUES,
        others,
    );
    stage.store_u64(Region::Elements.mutable(), address, 0, value);
}

/// Marks the backing at `values` as counting no others (`OTHERS_UNKNOWN`), so stores through a
/// view of it need not keep the count (`replace_uncounted_element`).
#[inline(always)]
pub fn uncount_backing<S: Stage>(stage: &mut S, values: S::Word) {
    let unknown = stage.constant(u64::from(crate::heap::OTHERS_UNKNOWN));
    stage.store_u32(
        Region::Elements.mutable(),
        values,
        crate::heap::OTHERS_FROM_VALUES,
        unknown,
    );
}

/// `replace_element` on a backing whose count is `OTHERS_UNKNOWN`: the count stays unknown
/// (`recount`), so the write is the element's alone.
#[inline(always)]
pub fn replace_uncounted_element<S: Stage>(stage: &mut S, address: S::Word, value: S::Word) {
    stage.store_u64(Region::Elements.mutable(), address, 0, value);
}

/// The write of an append of `value` at `address`, the slot past the `length` of the backing at
/// `values`: the count of others follows `replace_element`'s, the element is stored and the length
/// advances, which is returned as the new length.
#[inline(always)]
fn write_appended<S: Stage>(
    stage: &mut S,
    values: S::Word,
    address: S::Word,
    length: S::Word,
    value: S::Word,
) -> S::Word {
    count_other(stage, values, value);
    stage.store_u64(Region::Elements.mutable(), address, 0, value);
    let grown = stage.add_imm(length, 1u32);
    store_flagged_length(stage, values, grown);
    grown
}

/// Counts `value` among the others of the backing at `values`, as `replace_element` counts an
/// element that replaces none.
#[inline(always)]
fn count_other<S: Stage>(stage: &mut S, values: S::Word, value: S::Word) {
    let at = crate::heap::OTHERS_FROM_VALUES;
    let others = stage.load_u32(Region::Elements.mutable(), values, at);
    let (added, none) = (other(stage, value), stage.constant(0));
    let others = recount(stage, others, added, none);
    stage.store_u32(Region::Elements.mutable(), values, at, others);
}

/// Stores `length` as the count of the backing at `values`; the length word keeps its flags
/// (`LEN_FLAGS_MASK`: a 1-based origin) past the count.
#[inline(always)]
fn store_flagged_length<S: Stage>(stage: &mut S, values: S::Word, length: S::Word) {
    let at = crate::heap::LENGTH_FROM_VALUES;
    let flagged = stage.load_u32(Region::Elements.mutable(), values, at);
    let flags = stage.and_imm(flagged, u64::from(crate::heap::LEN_FLAGS_MASK));
    let word = stage.or(flags, length);
    let word = stage.uextend32(word);
    stage.store_u32(Region::Elements.mutable(), values, at, word);
}

/// Appends `value` at `index` of the dense backing at `values`, which holds `length` values
/// and room for `capacity`, as its owner proved: `None` (leaving at `miss`) unless `index` is
/// the length and the room has a slot past it. The new element counts among the backing's
/// others as `replace_element` counts one, and the backing's length advances; the new
/// length is the answer. `index`, `length` and `capacity` share one width.
#[inline(always)]
pub fn append_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    capacity: S::Word,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let past = stage.sub(index, length);
    let at_end = stage.eq_imm(past, 0u32);
    stage.guard(at_end, miss)?;
    let room = stage.ult(length, capacity);
    stage.guard(room, miss)?;
    let offset = stage.uextend32(length);
    let offset = stage.mul_imm(offset, std::mem::size_of::<crate::Value>() as u64);
    let address = stage.add(values, offset);
    Some(write_appended(stage, values, address, length, value))
}

/// The backing `store_added` writes into: wide or double, the array's own, extensible and plain
/// (`resizable_backing`), with its prototype's link `chain` while the index-free chain proof is
/// held. Returns the backing with its count, the double flag and the origin (`wide_or_double`).
/// Guards that `object`'s prototype is null or equals the held index-free chain proof `chain`.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
pub(super) fn index_free_proto<S: super::super::NumericStage>(
    stage: &mut S,
    object: S::Word,
    chain: S::Word,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let link = super::super::object::proto_link(stage, object);
    let null_proto = stage.eq_imm(link, u64::from(OBJECT.proto_mask));
    let has_chain = stage.ne_imm(chain, 0u32);
    let matches_chain = stage.eq(link, chain);
    let proved = stage.both(has_chain, matches_chain);
    let safe = stage.either(null_proto, proved);
    stage.guard(safe, miss)
}

#[inline(always)]
fn fillable_proto_free<S: super::super::NumericStage>(
    stage: &mut S,
    object: S::Word,
    chain: S::Word,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let aux = super::super::object::aux_word(stage, object);
    let meta = stage.and_imm(aux, u64::from(OBJECT.meta_descriptor_flag));
    let plain_meta = stage.eq_imm(meta, 0u32);
    stage.guard(plain_meta, miss)?;
    index_free_proto(stage, object, chain, miss)
}

/// Adds `value` as the element at the int32 `key` (a value word) of the direct array `base` among
/// the array records at `record_base`, whose store the caller proved passes the write barrier
/// unlogged, where the element is absent: inline array slot stored if `OBJECT_INLINE_STORAGE`, else
/// backed hole filled (`fill_present_hole`) or appended in room (`append_in_room`).
#[inline(always)]
pub fn store_added<S: super::super::NumericStage>(
    stage: &mut S,
    record_base: S::Word,
    chain: S::Word,
    (base, key, value): (S::Word, S::Word, S::Word),
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let index = int32_index(stage, key, miss)?;
    let record = guarded_array_record(stage, record_base, base, miss)?;
    let object = stage.add_imm(record, ARRAY.object_offset as u64);
    let inline = super::super::object::inline_storage(stage, object);
    stage
        .choose_leaving(
            inline,
            #[inline(always)]
            |stage| {
                inline_backing::store_inline_element(stage, object, chain, index, value, miss)
                    .map(|()| value)
            },
            #[inline(always)]
            |stage| store_backed_added(stage, (record, object), chain, index, value, miss),
        )
        .map(|_| ())
}

#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn store_backed_added<S: super::super::NumericStage>(
    stage: &mut S,
    (record, object): (S::Word, S::Word),
    chain: S::Word,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let flagged = record_backing(stage, record);
    let (length, double, origin) = wide_or_double(stage, flagged.length, miss)?;
    let backing = Backing { length, ..flagged };
    resizable_backing(stage, backing, miss)?;
    fillable_proto_free(stage, object, chain, miss)?;
    let zero_origin = stage.eq_imm(origin, 0u32);
    let defined = stage.ne_imm(value, crate::Value::UNDEFINED.to_bits());
    let present = stage.either(zero_origin, defined);
    stage.guard(present, miss)?;
    let slot = stage.sub(index, origin);
    let inside = stage.ult(slot, backing.length);
    stage.choose_leaving(
        inside,
        #[inline(always)]
        |stage| {
            fill_present_hole(stage, backing, (double, zero_origin), slot, value, miss)
                .map(|()| value)
        },
        #[inline(always)]
        |stage| append_at_length(stage, backing, double, slot, value, miss),
    )
}

/// The index an int32 `key` (a value word) names; a negative one leaves at `miss`.
#[inline(always)]
fn int32_index<S: Stage>(stage: &mut S, key: S::Word, miss: S::Miss) -> Option<S::Word> {
    let index = super::super::value::int_payload(stage, key);
    let over = stage.ugt_imm(index, u64::from(i32::MAX as u32));
    let within_int = stage.not(over);
    stage.guard(within_int, miss)?;
    Some(index)
}

/// `value` appended at `slot` of a wide `backing` (`double` zero) whose length `slot` is, into
/// its room (`append_in_room`); any other slot leaves at `miss`.
#[inline(always)]
fn append_at_length<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    double: S::Word,
    slot: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (wide, at_end) = (stage.eq_imm(double, 0u32), stage.eq(slot, backing.length));
    let appends = stage.both(wide, at_end);
    stage.guard(appends, miss)?;
    append_in_room(stage, backing, value, miss)
}

/// The hole at `slot` inside `backing` filled with `value`: a double backing's as
/// `fill_double_hole` writes it (0-based only, as `replace_present` converts), a wide one's as
/// `replace_element`; any present element leaves at `miss`.
#[inline(always)]
fn fill_present_hole<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    (double, zero_origin): (S::Word, S::Cond),
    slot: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let (address, old) = loaded_element(stage, backing.values, slot);
    let hole = stage.eq_imm(old, crate::Value::DELETED.to_bits());
    stage.guard(hole, miss)?;
    let is_double = stage.ne_imm(double, 0u32);
    stage
        .choose_leaving(
            is_double,
            #[inline(always)]
            |stage| {
                stage.guard(zero_origin, miss)?;
                fill_double_hole(stage, backing, address, value, miss).map(|()| value)
            },
            #[inline(always)]
            |stage| {
                replace_element(stage, backing.values, address, old, value);
                Some(value)
            },
        )
        .map(|_| ())
}

/// The guards of `fill_double_hole`: `value` is a Number the backing's count admits (it is not
/// unknown), and it is not an int32 filling a backing whose every element is a hole, which the VM
/// widens. Returns the int32 test of `value` and the backing's count of holes.
#[inline(always)]
fn admit_double_hole<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    value: S::Word,
    miss: S::Miss,
) -> Option<(S::Cond, S::Word)> {
    let (double, int) = super::super::value::number_classes(stage, value);
    let number = stage.either(double, int);
    let holes = stage.load_u32(
        Region::Elements.mutable(),
        backing.values,
        crate::heap::OTHERS_FROM_VALUES,
    );
    let counted = stage.ne_imm(holes, u64::from(crate::heap::OTHERS_UNKNOWN));
    let admitted = stage.both(number, counted);
    stage.guard(admitted, miss)?;
    let all_holes = stage.eq(holes, backing.length);
    let widens = stage.both(int, all_holes);
    stage.guard_false(widens, miss)?;
    Some((int, holes))
}

/// `fill_hole`'s write into the hole at `address` of a double backing (`heap::DOUBLE_LEN`), as the
/// VM's store makes it (`ArrayElements::replace_encoded_in_place`): a Number's binary64 (an int32
/// converted, any other Number its own word), the backing counting one hole fewer (a double
/// backing's count is of its holes). Holes alone taking an int32 leave, for the VM to make them
/// wide holes; so do any other value and a backing whose count is unknown.
#[inline(always)]
fn fill_double_hole<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    address: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let (int, holes) = admit_double_hole(stage, backing, value, miss)?;
    let fewer = stage.add_imm(holes, u64::from(u32::MAX));
    let fewer = stage.and_imm(fewer, u64::from(u32::MAX));
    stage.store_u32(
        Region::Elements.mutable(),
        backing.values,
        crate::heap::OTHERS_FROM_VALUES,
        fewer,
    );
    stage.effect_if(
        int,
        #[inline(always)]
        |stage| {
            let integer = stage.narrow(value);
            let number = stage.i32_to_f64(integer);
            stage.store_f64(Region::Elements.mutable(), address, 0, number);
        },
        #[inline(always)]
        |stage| stage.store_u64(Region::Elements.mutable(), address, 0, value),
    );
    Some(())
}

/// Appends `value`, a Number word whose store passes the write barrier unlogged, at the length
/// of the writable `backing` (`writable_backing`) while its capacity word proves a slot past the
/// length; `None` (leaving at `miss`, before any write) for a full backing, which the VM grows.
/// The capacity word changes only where the backing is allocated or grown, so room is a layout
/// fact the row reads, not a VM reserve.
#[inline(always)]
pub(crate) fn append_in_room<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let word = stage.load_u32(
        Region::Elements.mutable(),
        backing.header,
        ARRAY.header_capacity_offset as i32,
    );
    let capacity = stage.and_imm(word, u64::from(ARRAY.capacity_mask));
    append_element(
        stage,
        backing.values,
        backing.length,
        capacity,
        backing.length,
        value,
        miss,
    )
}

/// A backing's count of other values once a write added `added` and overwrote `removed`;
/// `OTHERS_UNKNOWN` stays unknown. Subtracting first keeps an exact count from overflowing.
#[inline(always)]
pub(in super::super) fn recount<S: Stage>(
    stage: &mut S,
    others: S::Word,
    added: S::Word,
    removed: S::Word,
) -> S::Word {
    let removed_first = stage.sub(others, removed);
    let recounted = stage.add(removed_first, added);
    let unknown = stage.eq_imm(others, u64::from(crate::heap::OTHERS_UNKNOWN));
    stage.select(unknown, others, recounted)
}

/// One where `value` counts among a backing's others (it is no int32), else zero.
#[inline(always)]
pub(in super::super) fn other<S: Stage>(stage: &mut S, value: S::Word) -> S::Word {
    let int = super::super::value::is_int(stage, value);
    let (zero, one) = (stage.constant(0), stage.constant(1));
    stage.select(int, zero, one)
}
