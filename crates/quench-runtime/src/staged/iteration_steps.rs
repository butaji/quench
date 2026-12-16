//! The array values step of the iteration protocol as a staged row: `%ArrayIteratorPrototype%.next`
//! of a built-in array iterator over a plain array, whose step a for-of or destructuring site makes
//! with no call and, delivered to the step's own `done` and `value` reads
//! (`call_iteration::step_yielded`), no result object. The interpreter runs it on `Concrete`; a step
//! the row does not prove leaves at `miss` for the general step, which also takes the step past the
//! end (it marks the iterator done, once per loop) and any hole.

use super::concrete_projection::concrete_projection;
use super::region::Region;
use super::stage::{Family, family_base, id_of_bits};
use super::{Concrete, Stage, Table, elements};
use crate::heap::ELEMENT_RUN_LEN_OFFSET;
use crate::heap::NATIVE_ITERATOR_LAYOUT as ITERATOR;
use crate::value::ValueLayout;
use crate::staged::ArenaStage;

/// The iterator arena's records: a direct iterator's id names one by its index.
#[derive(Clone, Copy)]
pub(crate) struct IteratorRecords;

impl Family for IteratorRecords {
    const TABLE: Table = Table::IteratorRecords;
    const STRIDE: u64 = ITERATOR.record_size as u64;
}

/// The record of the direct iterator `iterator` among the iterator records, which must be present:
/// else leave at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn iterator_record<S: ArenaStage>(
    stage: &mut S,
    iterator: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let family = stage.and_imm(iterator, ValueLayout::HEAP_FAMILY_MASK);
    let direct = stage.eq_imm(family, ValueLayout::DIRECT_ITERATOR_TAG);
    stage.guard(direct, miss)?;
    let present = family_base::<S, IteratorRecords>(stage);
    let present = stage.ne_imm(present, 0u32);
    stage.guard(present, miss)?;
    Some(id_of_bits::<S, IteratorRecords>(stage, iterator).resolve(stage))
}

/// The low half of the position of the iterator record `record`, where it steps an array's values,
/// is not done, and its position fits that half (an array's dense backing never passes it): else
/// leave at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn values_position<S: Stage>(stage: &mut S, record: S::Word, miss: S::Miss) -> Option<S::Word> {
    let at = Region::Records.mutable();
    let kind = stage.load_u8(at, record, ITERATOR.kind_offset as i32);
    let other = stage.ugt_imm(kind, u64::from(ITERATOR.values_kinds - 1));
    let values = stage.not(other);
    stage.guard(values, miss)?;
    let done = stage.load_u8(at, record, ITERATOR.done_offset as i32);
    let running = stage.eq_imm(done, 0u32);
    stage.guard(running, miss)?;
    let high = stage.load_u32(at, record, ITERATOR.position_high_offset as i32);
    let narrow = stage.eq_imm(high, 0u32);
    stage.guard(narrow, miss)?;
    Some(stage.load_u32(at, record, ITERATOR.index_offset as i32))
}

/// The element the step of `iterator` by `method` yields, the iterator moved past it: `method` is
/// `next`, the shared `%ArrayIteratorPrototype%.next` the native table roots, `iterator` a direct
/// array values iterator not done (among the records at `iterators`), its source a direct array
/// without extras with a wide backing (among the array records: no indexed descriptor,
/// arguments map, sparse or encoded elements) and a present element at its position. Anything else leaves at `miss` before any
/// write: the general step decides it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn array_values_next<S: ArenaStage>(
    stage: &mut S,
    (iterator, method, next): (S::Word, S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    super::guard::same_word(stage, method, next, miss)?;
    let record = iterator_record(stage, iterator, miss)?;
    let position = values_position(stage, record, miss)?;
    let at = Region::Records.mutable();
    let source = stage.load_u64(at, record, ITERATOR.source_offset as i32);
    let edge = quench_facts::fact_edge::FactEdge::core_check_debt();
    let header = super::proof::ArrayRecord::guard(stage, source, miss, &edge)?
        .plain_header(stage, miss, &edge)?;
    let length = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ELEMENT_RUN_LEN_OFFSET as i32,
    );
    // A narrow or double backing (`ArrayElements::is_encoded`) flags its length's top bits:
    // its words are no values.
    let encoded = stage.ugt_imm(length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    let wide = stage.not(encoded);
    stage.guard(wide, miss)?;
    let values = elements::first_value(stage, header);
    let (_, element) = elements::dense_element(stage, values, length, position, miss)?;
    let moved = stage.add_imm(position, 1u32);
    stage.store_u32(at, record, ITERATOR.index_offset as i32, moved);
    Some(element)
}

concrete_projection!(
    /// The interpreter's reading of `array_values_next` over the iterator and array records of `heap`;
    /// `None` leaves the step to the general one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_array_values_next(
        heap: &crate::heap::Heap,
        values: (crate::Value, crate::Value, crate::Value),
    ) -> Option<crate::Value> => array_values_next_of, direct
);

/// `array_values_next` on the interpreter's `Concrete` reading of `heap`'s records.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn array_values_next_of(
    heap: &crate::heap::Heap,
    (iterator, method, next): (crate::Value, crate::Value, crate::Value),
) -> Option<crate::Value> {
    array_values_next(
        &mut Concrete::reading(heap),
        (iterator.to_bits(), method.to_bits(), next.to_bits()),
        (),
    )
    .map(crate::Value::from_bits)
}
