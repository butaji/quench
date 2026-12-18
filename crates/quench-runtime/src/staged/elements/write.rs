//! Dense array writes: element replacement with the backing's count of others kept, appends into
//! room, and the fills of holes a store may make in place.

use super::backing::{Backing, Resizable, flagged_backing, resizable_backing};
use super::view::wide_or_double;
use super::*;
use crate::heap::{
    ELEMENT_RUN_CAPACITY_OFFSET, ELEMENT_RUN_LEN_OFFSET, ELEMENT_RUN_OTHERS_OFFSET,
};

/// Replaces the present element `index` of the dense backing at `values`, which held
/// `old`, with `value`: the backing's count of values that are no int32 (its others) follows
/// the write, and a count native code made unknown (`OTHERS_UNKNOWN`) stays unknown. The
/// count subtracts first, so an exact count never overflows on the way.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn replace_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    address: S::Word,
    old: S::Word,
    value: S::Word,
) {
    let removed = other(stage, old);
    write_counted(stage, values, address, value, removed);
}

/// `replace_element` on a backing whose count is `OTHERS_UNKNOWN`: the count stays unknown
/// (`recount`), so the write is the element's alone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn replace_uncounted_element<S: Stage>(stage: &mut S, address: S::Word, value: S::Word) {
    stage.store_u64(Region::Elements.mutable(), address, 0, value);
}

/// Both insertion and replacement change the count by the difference between
/// the new and old contributions. An unchanged class needs no header access,
/// including when the owner has suspended counting.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn write_counted<S: Stage>(
    stage: &mut S,
    values: S::Word,
    address: S::Word,
    value: S::Word,
    removed: S::Word,
) {
    let added = other(stage, value);
    adjust_count(stage, values, added, removed);
    replace_uncounted_element(stage, address, value);
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn adjust_count<S: Stage>(stage: &mut S, values: S::Word, added: S::Word, removed: S::Word) {
    let unchanged = stage.eq(added, removed);
    stage.effect_if(
        unchanged,
        |_| {},
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let at = from_values(ELEMENT_RUN_OTHERS_OFFSET);
            let others = stage.load_u32(Region::Elements.mutable(), values, at);
            let others = recount(stage, others, added, removed);
            stage.store_u32(Region::Elements.mutable(), values, at, others);
        },
    );
}

/// Appends `value` at `index` of the dense backing at `values`, which holds `length` values
/// and room for `capacity`, as its owner proved: `None` (leaving at `miss`) unless `index` is
/// the length and the room has a slot past it. The new element counts among the backing's
/// others as `replace_element` counts one, and the backing's length advances; the new
/// length is the answer. `index`, `length` and `capacity` share one width.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    let at = from_values(ELEMENT_RUN_LEN_OFFSET);
    let flagged = stage.load_u32(Region::Elements.mutable(), values, at);
    append_at_end(stage, values, length, flagged, capacity, value, miss)
}

/// The slot is already known to be the end. Increment the original header word
/// so the origin survives without a second load. Capacity has more count bits
/// than length, so room alone does not rule out a carry into the origin.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn append_at_end<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    flagged: S::Word,
    capacity: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let room = stage.ult(length, capacity);
    stage.guard(room, miss)?;
    let full = stage.ugt_imm(length, u64::from(!crate::heap::LEN_FLAGS_MASK - 1));
    let fits = stage.not(full);
    stage.guard(fits, miss)?;
    let offset = stage.uextend32(length);
    let offset = stage.mul_imm(offset, std::mem::size_of::<crate::Value>() as u64);
    let address = stage.add(values, offset);
    let none = stage.constant(0);
    write_counted(stage, values, address, value, none);
    let at = from_values(ELEMENT_RUN_LEN_OFFSET);
    let next = stage.add_imm(flagged, 1u32);
    stage.store_u32(Region::Elements.mutable(), values, at, next);
    Some(stage.add_imm(length, 1u32))
}

/// The backing `store_added` writes into: wide or double, owned by its record alone, extensible
/// and plain, with no possible inherited index or hook (`clear_lookup`): a direct array's
/// (`writable_backing`) or a direct object's (`object_fillable_header`), one path for both
/// families, as `writable_indexed_header` is for replacement. Returns the backing with its double
/// flag, its origin and its flagged length word (`wide_or_double`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn fillable_backing<S: super::super::NumericStage + super::super::ArenaStage>(
    stage: &mut S,
    (chain, clear_shape): (S::Word, Option<S::Word>),
    base: S::Word,
    miss: S::Miss,
) -> Option<(Backing<S::Word, Resizable>, [S::Word; 3])> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let is_array = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
    let header = stage.choose_leaving(
        is_array,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            // A wide or a double backing (`new Array(n)`'s holes start double); a narrow one leaves.
            let flagged = flagged_backing(stage, base, miss)?;
            let backing = resizable_backing(stage, flagged, miss)?;
            let object = stage.add_imm(backing.record, ARRAY.object_offset as u64);
            clear_lookup(stage, object, (|_| Some(chain), clear_shape), miss)?;
            Some(backing.header)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let (_, record) = super::super::object::direct_object_record(stage, base, miss)?;
            let header = super::backing::object_fillable_header(stage, record, miss)?;
            clear_lookup(stage, record, (|_| Some(chain), clear_shape), miss)?;
            Some(header)
        },
    )?;
    let (values, flagged) = super::backing::header_backing(stage, header);
    let (length, double, origin) = wide_or_double(stage, flagged, miss)?;
    Some((Backing::fillable(header, values, length), [double, origin, flagged]))
}

/// The writable span already proves a unique, wide backing. A hole still
/// needs a direct array with no extras, extensible and free of inherited keys.
/// These facts may change while a replacement proof remains valid.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_span_hole<S: super::super::NumericStage + super::super::ArenaStage>(
    stage: &mut S,
    chain: impl FnOnce(&mut S) -> Option<S::Word>,
    base: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let record = backing::guarded_array_record(stage, base, miss)?;
    backing::plain_run(stage, record, miss)?;
    backing::unbarred_record(stage, record, crate::heap::NATIVE_ARRAY_LAYOUT.integrity_mask, miss)?;
    let object = stage.add_imm(record, crate::heap::NATIVE_ARRAY_LAYOUT.object_offset as u64);
    clear_lookup(stage, object, (chain, None), miss)
}

/// Whether no hook and no inherited index can claim an element added to the object at `object`
/// (its object part): its exact shape keeps no metatable, and its prototype link is null or the one
/// the held index-free chain proof covers (`chain`, zero while none is held). The shape keeps no
/// metatable where it is empty, or where it is the shape the store's site proved hook-free
/// (`clear_shape`, `Vm::lookup_clear_shape`): a shape gains no metatable in place. The chain proof
/// speaks of inherited keys only, so it never stands for the shape: a Lua table's null link is
/// index-free while its metatable's `__newindex` still claims the store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn clear_lookup<S: super::super::NumericStage + super::super::ArenaStage>(
    stage: &mut S,
    object: S::Word,
    (chain, clear_shape): (impl FnOnce(&mut S) -> Option<S::Word>, Option<S::Word>),
    miss: S::Miss,
) -> Option<()> {
    let shape = super::super::object::exact_shape(stage, object);
    let unnamed = stage.eq_imm(shape, 0u32);
    let unhooked = match clear_shape {
        Some(clear) => {
            let proved = stage.eq(shape, clear);
            stage.either(unnamed, proved)
        }
        None => unnamed,
    };
    stage.guard(unhooked, miss)?;
    let link = super::super::object::proto_link(stage, object);
    let null = stage.eq_imm(link, u64::from(crate::heap::NATIVE_OBJECT_LAYOUT.proto_mask));
    if stage.known(null) == Some(true) {
        return Some(());
    }
    let chain = chain(stage)?;
    let held = stage.ne_imm(chain, 0u32);
    let linked = stage.eq(link, chain);
    let inherited_clear = stage.both(held, linked);
    let clear = stage.either(inherited_clear, null);
    stage.guard(clear, miss)
}

/// Adds `value` as the element at the int32 `key` (a value word) of the direct array `base` among
/// the array records, whose store the caller proved passes the write barrier
/// unlogged, where the element is absent: OrdinarySet then defines a plain data element, one write
/// in place, where the backing is wide or double, the array's own, extensible and plain
/// (`writable_backing`) and either unnamed with a null prototype or covered by the held
/// index-free chain proof (`chain`, zero while none is held). The element is a hole inside
/// the backing, filled (`fill_present_hole`), or the slot at its length of a wide backing with
/// room, appended (`append_in_room`). A 1-based backing (`origin` one) shifts the key and takes no
/// `undefined`, its absence. `None` (leaving at `miss`, before any write) for any other store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn store_added<S: super::super::NumericStage + super::super::ArenaStage>(
    stage: &mut S,
    lookup: (S::Word, Option<S::Word>),
    (base, key, value): (S::Word, S::Word, S::Word),
    miss: S::Miss,
) -> Option<()> {
    let index = int32_index(stage, key, miss)?;
    let (backing, [double, origin, flagged]) = fillable_backing(stage, lookup, base, miss)?;
    let zero_origin = stage.eq_imm(origin, 0u32);
    let defined = stage.ne_imm(value, crate::Value::UNDEFINED.to_bits());
    let present = stage.either(zero_origin, defined);
    stage.guard(present, miss)?;
    // An index below the origin wraps past every length, and leaves at both tests below.
    let slot = stage.sub(index, origin);
    let inside = stage.ult(slot, backing.length);
    stage
        .choose_leaving(
            inside,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                fill_present_hole(stage, backing, (double, zero_origin), slot, value, miss)
                    .map(|()| value)
            },
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| append_at_length(stage, backing, double, flagged, slot, value, miss),
        )
        .map(|_| ())
}

/// The index an int32 `key` (a value word) names; a negative one leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int32_index<S: Stage>(stage: &mut S, key: S::Word, miss: S::Miss) -> Option<S::Word> {
    let index = super::super::value::int_payload(stage, key);
    let over = stage.ugt_imm(index, u64::from(i32::MAX as u32));
    let within_int = stage.not(over);
    stage.guard(within_int, miss)?;
    Some(index)
}

/// `value` appended at `slot` of a wide `backing` (`double` zero) whose length `slot` is, into
/// its room (`append_in_room`); any other slot leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn append_at_length<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word, Resizable>,
    double: S::Word,
    flagged: S::Word,
    slot: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (wide, at_end) = (stage.eq_imm(double, 0u32), stage.eq(slot, backing.length));
    let appends = stage.both(wide, at_end);
    stage.guard(appends, miss)?;
    append_in_room(stage, backing, flagged, value, miss)
}

/// The hole at `slot` inside `backing` filled with `value`: a double backing's as
/// `fill_double_hole` writes it (0-based only, as `replace_present` converts), a wide one's as
/// `replace_element`; any present element leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fill_present_hole<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word, Resizable>,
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
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                stage.guard(zero_origin, miss)?;
                fill_double_hole(stage, backing, address, value, miss).map(|()| value)
            },
            #[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn admit_double_hole<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word, Resizable>,
    value: S::Word,
    miss: S::Miss,
) -> Option<(S::Cond, S::Word)> {
    let (double, int) = super::super::value::number_classes(stage, value);
    let number = stage.either(double, int);
    let holes = stage.load_u32(
        Region::Elements.mutable(),
        backing.values,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fill_double_hole<S: super::super::NumericStage>(
    stage: &mut S,
    backing: Backing<S::Word, Resizable>,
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
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
        fewer,
    );
    stage.effect_if(
        int,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let integer = stage.narrow(value);
            let number = stage.i32_to_f64(integer);
            stage.store_f64(Region::Elements.mutable(), address, 0, number);
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.store_u64(Region::Elements.mutable(), address, 0, value),
    );
    Some(())
}

/// Appends `value`, a Number word whose store passes the write barrier unlogged, at the length
/// of the writable `backing` (`writable_backing`) while its capacity word proves a slot past the
/// length; `None` (leaving at `miss`, before any write) for a full backing, which the VM grows.
/// The capacity word changes only where the backing is allocated or grown, so room is a layout
/// fact the row reads, not a VM reserve.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn append_in_room<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word, Resizable>,
    flagged: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let capacity = capacity(stage, backing);
    append_at_end(
        stage,
        backing.values,
        backing.length,
        flagged,
        capacity,
        value,
        miss,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn capacity<S: Stage>(stage: &mut S, backing: Backing<S::Word, Resizable>) -> S::Word {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let word = stage.load_u32(
        Region::Elements.mutable(),
        backing.header,
        ELEMENT_RUN_CAPACITY_OFFSET as i32,
    );
    stage.and_imm(word, u64::from(ARRAY.capacity_mask))
}

/// Repeated `append_at_end` with no intervening observers. Publish the
/// length only after all appended slots have been initialized. The origin
/// remains in the high bits and the count of other values changes once.
#[cfg(not(stencil_build))]
#[inline]
pub(super) fn append_run(
    stage: &mut super::super::Concrete<super::super::Arenas>,
    backing: Backing<u64, Resizable>,
    flagged: u64,
    element: super::concrete::Immediate,
    requested: u64,
) -> u64 {
    if requested == 0 {
        return 0;
    }
    let limit = capacity(stage, backing).min(u64::from(!crate::heap::LEN_FLAGS_MASK));
    let count = requested.min(limit.saturating_sub(backing.length));
    if count == 0 {
        return 0;
    }
    let word = element.word().to_bits();
    let stride = std::mem::size_of::<crate::Value>() as u64;
    for index in backing.length..backing.length + count {
        replace_uncounted_element(stage, backing.values + stride * index, word);
    }
    let added = count * other(stage, word);
    adjust_count(stage, backing.values, added, 0);
    let at = from_values(ELEMENT_RUN_LEN_OFFSET);
    stage.store_u32(Region::Elements.mutable(), backing.values, at, flagged + count);
    count
}

/// A backing's count of other values once a write added `added` and overwrote `removed`;
/// `OTHERS_UNKNOWN` stays unknown. Subtracting first keeps an exact count from overflowing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in super::super) fn other<S: Stage>(stage: &mut S, value: S::Word) -> S::Word {
    let int = super::super::value::is_kind(stage, value, super::super::value::Kind::Int32);
    let (zero, one) = (stage.constant(0), stage.constant(1));
    stage.select(int, zero, one)
}
