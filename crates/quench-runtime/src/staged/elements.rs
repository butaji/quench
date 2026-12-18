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
#[path = "elements/sequence.rs"]
mod sequence;
#[path = "elements/view.rs"]
mod view;
#[path = "elements/write.rs"]
mod write;

use super::Stage;
#[cfg(not(stencil_build))]
#[allow(unused_imports)]
pub use super::double_view::{double_view};
use super::region::Region;
pub use backing::{
    Backing, CollectionLayout, array_backing, array_length, array_record,
    plain_array_of, record_backing, writable_backing,
};
pub(crate) use backing::{ArrayRecords, any_backing_element, resizable_backing};
pub(crate) use backing::array_header;
pub use sequence::sequence_length;
#[cfg(not(stencil_build))]
pub(crate) use concrete::{
    concrete_append_in_room, concrete_array_length, concrete_other, concrete_record_element,
    concrete_recount,
};
#[cfg(not(stencil_build))]
pub use concrete::{concrete_replace_elements};
#[cfg(not(stencil_build))]
pub(super) use concrete::{FillRange, immediate};

/// One activation's evidence for the three projections of an indexed local.
/// The value and length are tagged words. Only the backing is an address.
#[cfg(not(stencil_build))]
pub struct TaggedEntry<W> {
    pub base: W,
    pub length: W,
    pub values: W,
}

/// A direct array whose run is compatible with a tagged entry view. The
/// origin bit is independent of the representation. A caller retaining the
/// result must exclude guest reentry and backing replacement until last use.
#[cfg(not(stencil_build))]
pub fn tagged_entry<S: super::ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<TaggedEntry<S::Word>> {
    let run = backing::flagged_backing(stage, base, miss)?;
    let encoded = stage.and_imm(run.length, u64::from(crate::heap::ENCODED_LEN));
    let tagged = stage.eq_imm(encoded, 0u32);
    stage.guard(tagged, miss)?;
    let length = backing::tagged_length(stage, run.length, miss)?;
    Some(TaggedEntry { base, length, values: run.values })
}

#[cfg(not(stencil_build))]
pub use view::{guard_zero_origin, specialize_wide_view};
pub use view::{DenseEncoding, DenseView, prove_view};
#[cfg(any(not(stencil_build), stencil_family = "element"))]
pub use view::live_view;
pub(crate) use view::{read_element, replace_with};
#[cfg(test)]
pub(crate) use view::replace_present;
pub use write::{
    append_element, store_added, replace_element, replace_uncounted_element,
};
pub(super) use write::{admit_span_hole, append_at_end, other, recount};

/// The length and origin of every backed layout. The origin varies per array,
/// but the position of its bit is known even across codegen units.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn length_and_origin<S: Stage>(stage: &mut S, header: S::Word) -> (S::Word, S::Word) {
    (header_count(stage, header), header_origin(stage, header))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn header_count<S: Stage>(stage: &mut S, header: S::Word) -> S::Word {
    stage.and_imm(header, u64::from(!crate::heap::LEN_FLAGS_MASK))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn header_origin<S: Stage>(stage: &mut S, header: S::Word) -> S::Word {
    let shifted = stage.shr_imm(header, const { crate::heap::Origin::header_shift() });
    stage.and_imm(shifted, 1u32)
}

/// An entry retains the address of a wide run. A store can change the
/// encoding in place, so recheck its width before interpreting a word as
/// a value. An incompatible run has no accessible slots. The origin only
/// shifts the index and remains part of the view for both reads and writes.
#[cfg(any(stencil_build, test))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn entry_view<S: Stage>(
    stage: &mut S,
    values: S::Word,
    header: S::Word,
) -> DenseView<S::Word> {
    let (count, origin) = length_and_origin(stage, header);
    let encoded = stage.and_imm(header, u64::from(crate::heap::ENCODED_LEN));
    let wide = stage.eq_imm(encoded, 0u32);
    let empty = stage.constant(0);
    DenseView {
        values,
        length: stage.select(wide, count, empty),
        encoding: DenseEncoding::Tagged(Some(origin)),
        packed: false,
        within: false,
        uncounted: false,
    }
}

/// Element `index` of the dense backing of `length` values at `values`, with its address:
/// `None` (leaving at `miss`) past the backing or at a hole (`Value::DELETED`), which the
/// caller resolves the long way. `index` and `length` share one width; the address widens
/// the index first, as an in-bounds int32 index's byte offset can pass `u32::MAX`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn present_element<S: Stage>(
    stage: &mut S,
    values: S::Word,
    index: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let (address, value) = loaded_element(stage, values, index);
    guard_present(stage, value, miss)?;
    Some((address, value))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn guard_present<S: Stage>(stage: &mut S, word: S::Word, miss: S::Miss) -> Option<()> {
    let present = stage.ne_imm(word, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)
}

/// The address and bits of element `index` of the backing at `values`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn loaded_element<S: Stage>(stage: &mut S, values: S::Word, index: S::Word) -> (S::Word, S::Word) {
    let offset = stage.uextend32(index);
    let offset = stage.mul_imm(offset, std::mem::size_of::<crate::Value>() as u64);
    let address = stage.add(values, offset);
    (
        address,
        stage.load_u64(Region::Elements.mutable(), address, 0),
    )
}

/// Only a zero-based double run canonicalizes whole numbers. Compare both
/// flags in their original positions so the decision needs one header test.
/// A one-based float keeps its subtype, including when it is integral.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_word<S: Stage>(stage: &mut S, word: S::Word, header: S::Word) -> S::Word {
    use crate::heap::{DOUBLE_LEN, Origin};
    let flags = stage.and_imm(header, u64::from(DOUBLE_LEN | Origin::One.header_bits()));
    let canonical = stage.eq_imm(flags, DOUBLE_LEN);
    stage.choose(
        canonical,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let number = stage.f64_from_bits(word);
            stage.box_number(super::Float64::of_row(number))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |_| word,
    )
}

/// The guard of an `index` against `length` a view did not prove below it (`DenseView::within`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
