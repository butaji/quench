//! A dense array backing's element read as a staged operation: the interpreter reads it on
//! `Concrete`, a specializer emits it.

#[path = "elements/backing.rs"]
mod backing;
#[cfg(not(stencil_build))]
#[path = "elements/concrete.rs"]
mod concrete;
#[path = "elements/inline_backing.rs"]
mod inline_backing;
#[path = "elements/run.rs"]
mod run;
pub(crate) use run::{ElementRuns, element_run, extras_run, first_value, from_values};
#[path = "elements/view.rs"]
mod view;
#[path = "elements/write.rs"]
mod write;

use super::Stage;
use crate::heap::ELEMENT_RUN_OTHERS_OFFSET;
#[cfg(not(stencil_build))]
#[allow(unused_imports)]
pub use super::double_view::{double_view, reloaded_double_view};
use super::region::Region;
pub use backing::{
    Backing, CollectionLayout, array_backing, array_length, array_record, collection_of,
    plain_array_of, record_backing, writable_backing,
};
pub(crate) use backing::{any_backing_element, resizable_backing};
pub(crate) use backing::array_header;
#[cfg(not(stencil_build))]
pub(crate) use concrete::{
    concrete_append_in_room, concrete_array_length, concrete_other, concrete_record_element,
    concrete_recount,
};
#[cfg(not(stencil_build))]
pub use concrete::{concrete_replace_elements, concrete_replace_run};
#[cfg(not(stencil_build))]
pub(super) use concrete::{FillRange, Immediate, immediate};
pub use view::DenseView;
pub(crate) use view::{prove_view, read_element, replace_present, replace_with};
#[cfg(stencil_build)]
pub(crate) use write::append_in_room;
pub use write::{
    append_element, store_added, replace_element, replace_uncounted_element, uncount_backing,
};
pub(super) use write::{admit_span_hole, append_at_end, other, recount};

/// The length and origin of every backed layout. The origin varies per array,
/// but the position of its bit is known even across codegen units.
#[inline(always)]
fn length_and_origin<S: Stage>(stage: &mut S, header: S::Word) -> (S::Word, S::Word) {
    let count = stage.and_imm(header, u64::from(!crate::heap::LEN_FLAGS_MASK));
    let shifted = stage.shr_imm(header, const { crate::heap::Origin::header_shift() });
    (count, stage.and_imm(shifted, 1u32))
}

/// Element `index` of the dense backing of `length` values at `values`, with its address:
/// `None` (leaving at `miss`) past the backing or at a hole (`Value::DELETED`), which the
/// caller resolves the long way. `index` and `length` share one width; the address widens
/// the index first, as an in-bounds int32 index's byte offset can pass `u32::MAX`.
#[inline(always)]
pub fn dense_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let in_bounds = stage.ult(index, length);
    stage.guard(in_bounds, miss)?;
    present_element(stage, values, index, miss)
}

/// `dense_element` where the hole's bits are a value like another, which the caller's proof
/// rejects (`DenseView::packed`): only the backing's end leaves at `miss`.
#[inline(always)]
pub fn packed_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let in_bounds = stage.ult(index, length);
    stage.guard(in_bounds, miss)?;
    Some(loaded_element(stage, values, index))
}

/// `dense_element` of an `index` the caller proved below the backing's length (a range
/// proof, `lane_region::int_ranges`): only a hole leaves at `miss`.
#[inline(always)]
pub fn present_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let (address, value) = loaded_element(stage, values, index);
    let present = stage.ne_imm(value, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    Some((address, value))
}

/// Proves the dense backing at `values` counts no others (its others field zero): every value
/// below its length is an int32 and none is a hole, so each element's word is an int32's and needs
/// no tag test (`int_element`). Leaves at `miss` otherwise, as a count of others does.
#[inline(always)]
pub fn int_only_backing<S: Stage>(stage: &mut S, values: S::Word, miss: S::Miss) -> Option<()> {
    let others = stage.load_u32(
        Region::Elements.mutable(),
        values,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
    );
    let none = stage.eq_imm(others, 0u32);
    stage.guard(none, miss)
}

/// Element `index` of an int-only backing (`int_only_backing`) of `length` values at `values`, as
/// its word: no hole test, since none is present. An `index` the caller did not prove below `length`
/// (`within` false) leaves at `miss` past it.
#[inline(always)]
pub fn int_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    length: S::Word,
    index: S::Word,
    within: bool,
    miss: S::Miss,
) -> Option<S::Word> {
    bounded(stage, within, length, index, miss)?;
    Some(loaded_element(stage, values, index).1)
}

/// The address and bits of element `index` of the backing at `values`.
#[inline(always)]
fn loaded_element<S: Stage>(stage: &mut S, values: S::Word, index: S::Word) -> (S::Word, S::Word) {
    let offset = stage.uextend32(index);
    let offset = stage.mul_imm(offset, std::mem::size_of::<crate::Value>() as u64);
    let address = stage.add(values, offset);
    (
        address,
        stage.load_u64(Region::Elements.mutable(), address, 0),
    )
}

/// Element `index`, which the caller proved below the length, of the double backing
/// (`heap::DOUBLE_LEN`) at `values`: the `Value` of the Number its word holds
/// (`Stage::box_number`, canonical: 3.0's bits read as the int32 3); `None` (leaving at `miss`)
/// at a hole, `Value::DELETED`'s word, which no box may canonicalize away. A double word is as
/// wide as a `Value`, so the element's address is a wide element's.
#[inline(always)]
fn double_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let word = loaded_element(stage, values, index).1;
    let present = stage.ne_imm(word, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    let number = stage.f64_from_bits(word);
    Some(stage.box_number(super::Float64::of_row(number)))
}

/// The guard of an `index` against `length` a view did not prove below it (`DenseView::within`).
#[inline(always)]
fn bounded<S: Stage>(
    stage: &mut S,
    within: bool,
    length: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<()> {
    if within {
        return Some(());
    }
    let in_bounds = stage.ult(index, length);
    stage.guard(in_bounds, miss)
}

#[cfg(test)]
#[path = "elements/tests.rs"]
mod tests;
