//! Dense array views: the backing an access reads or replaces through, proved once, and the
//! element reads and replacements through it.

use super::backing::{
    header_backing, indexed_backing, object_writable_header, writable_array_backing,
};
#[cfg(any(not(stencil_build), stencil_family = "element"))]
use crate::staged::element_rows::ElementView;
use super::write::{replace_element, replace_uncounted_element};
use super::*;
use crate::staged::{ArenaStage};

/// The evidence available at the view's entry. A known tagged run may have
/// a dynamic origin. A checked header supplies both facts from the same word.
#[derive(Clone, Copy)]
pub enum DenseEncoding<W> {
    Tagged(Option<W>),
    Header(W),
}

impl<W: Copy> DenseEncoding<W> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn origin<S: Stage<Word = W>>(self, stage: &mut S) -> Option<W> {
        match self {
            Self::Tagged(origin) => origin,
            Self::Header(header) => Some(header_origin(stage, header)),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn double<S: Stage<Word = W>>(self, stage: &mut S) -> Option<W> {
        match self {
            Self::Tagged(_) => None,
            Self::Header(header) => Some(stage.and_imm(header, u64::from(crate::heap::DOUBLE_LEN))),
        }
    }
}

/// A dense array's backing as an access reads it, once proved: its first value and its length,
/// in one width.
#[derive(Clone, Copy)]
pub struct DenseView<W> {
    pub values: W,
    pub length: W,
    /// Whether a read needs no hole test of its own: the access consumes the element through a
    /// proof that rejects a hole's bits (a Number read, whose proof sees a NaN pattern and
    /// leaves). A fact of the proof, known before any run, so the read compiles without the test.
    pub packed: bool,
    /// Whether the access's index is proved below `length` (a range proof,
    /// `lane_region::int_ranges`), so only the hole test remains.
    pub within: bool,
    pub encoding: DenseEncoding<W>,
    /// Whether the backing counts no others for this view (`OTHERS_UNKNOWN`, as a loop's hoisted
    /// writable view holds it: `emit_dense_array_uncounted`), so a store through it writes the
    /// element alone (`replace_uncounted_element`). A view proved by a store's own check keeps the
    /// count, `false`.
    pub uncounted: bool,
}

/// The view of `base`'s indexed store (`indexed_backing`: a direct array among the array records,
/// or a direct object), writable where `writable`
/// (`writable_array_backing`, `object_writable_header`), of a wide or a double backing (`DenseView::encoding`): `None` (leaving at `miss`)
/// for any other value or a narrow backing. A writable view reads no integrity bit: the caller
/// holds the ordinary-elements proof of `base` (`Heap::holds_ordinary_elements`), or checks it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn prove_view<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    let (values, length) = if writable {
        let header = writable_indexed_header(stage, base, miss)?;
        header_backing(stage, header)
    } else {
        indexed_backing(stage, base, miss)?
    };
    from_backing(stage, values, length, miss)
}

#[cfg(not(stencil_build))]
fn guard_header_zero_origin<S: Stage>(stage: &mut S, header: S::Word, miss: S::Miss) -> Option<()> {
    let origin_word = header_origin(stage, header);
    let zero_origin = stage.eq_imm(origin_word, 0u32);
    stage.guard(zero_origin, miss)
}

/// Guards that a hoisted `DenseView` has zero origin (`Origin::Zero`), leaving at `miss`.
#[cfg(not(stencil_build))]
pub fn guard_zero_origin<S: Stage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    let DenseEncoding::Header(header) = view.encoding else {
        return Some(());
    };
    guard_header_zero_origin(stage, header, miss)
}

/// Specializes a hoisted `DenseView` in a loop preheader for a wide backing: guards against
/// `DOUBLE_LEN`, narrows the encoding to `DenseEncoding::Tagged` (guarding `origin == 0` when
/// `fixed_zero_origin` holds, else caching `origin`), and when `writable` stores `OTHERS_UNKNOWN`
/// so in-loop stores emit zero counting overhead (`replace_uncounted_element`).
#[cfg(not(stencil_build))]
pub fn specialize_wide_view<S: Stage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    (writable, fixed_zero_origin): (bool, bool),
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    let DenseEncoding::Header(header) = view.encoding else {
        return Some(view);
    };
    let double = stage.and_imm(header, u64::from(crate::heap::DOUBLE_LEN));
    let wide = stage.eq_imm(double, 0u32);
    stage.guard(wide, miss)?;
    let encoding = if fixed_zero_origin {
        guard_header_zero_origin(stage, header, miss)?;
        DenseEncoding::Tagged(None)
    } else {
        DenseEncoding::Tagged(Some(header_origin(stage, header)))
    };
    if writable {
        let unknown = stage.constant(u64::from(crate::heap::OTHERS_UNKNOWN));
        stage.store_u32(
            Region::Elements.mutable(),
            view.values,
            from_values(crate::heap::ELEMENT_RUN_OTHERS_OFFSET),
            unknown,
        );
    }
    Some(DenseView {
        encoding,
        uncounted: writable,
        ..view
    })
}

/// Resolve a live view where a failed proof can fall through to the frame's
/// ordinary element path. A direct read consumes its backing immediately.
/// Stores still need the writable proof and barrier on the ordinary path.
#[cfg(any(not(stencil_build), stencil_family = "element"))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn live_view<S: ArenaStage<Cond = bool, Miss = ()>>(
    stage: &mut S,
    base: S::Word,
    writable: bool,
    records: impl FnOnce() -> Option<crate::staged::typed_view::TypedRecords<S::Word>>,
) -> Option<ElementView<S::Word>> {
    use crate::staged::typed_view::{ViewAccess, prove_typed_view};

    if !writable && let Some(backing) = super::backing::flagged_backing(stage, base, ()) {
        let view = from_backing(stage, backing.values, backing.length, ())?;
        return Some(ElementView::Dense(view));
    }
    let access = ViewAccess { kind: None, writable };
    prove_typed_view(stage, records()?, base, access, ()).map(ElementView::Typed)
}

/// Both indexed objects and direct arrays supply this same flagged backing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn from_backing<S: Stage>(
    stage: &mut S,
    values: S::Word,
    header: S::Word,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    check_width(stage, header, miss)?;
    let length = header_count(stage, header);
    Some(DenseView {
        values,
        length,
        packed: false,
        within: false,
        encoding: DenseEncoding::Header(header),
        uncounted: false,
    })
}

/// The header of `base`'s indexed store where it may be written: a direct array's among the array
/// records (`writable_array_backing`), or a direct object's (`object_writable_header`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn writable_indexed_header<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let is_array = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
    stage.choose_leaving(
        is_array,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| writable_array_backing(stage, base, miss).map(|backing| backing.header),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| object_writable_header(stage, base, miss),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn check_width<S: Stage>(stage: &mut S, header: S::Word, miss: S::Miss) -> Option<()> {
    let rejected = stage.and_imm(header, u64::from(crate::heap::NARROW_LEN));
    let unnarrow = stage.eq_imm(rejected, 0u32);
    stage.guard(unnarrow, miss)
}

/// A backing's flagged length word (`ENCODED_LEN`) as a view reads it: the count, the double flag
/// (`DenseView::encoding`), and the 1-based origin bit (`0` or `1`); `None` (leaving at `miss`) for
/// a narrow backing, whose decode only the interpreter's and the b-jit's reads make
/// (`any_backing_element`, `record_element`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn wide_or_double<S: Stage>(
    stage: &mut S,
    length: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word, S::Word)> {
    use crate::heap::DOUBLE_LEN;
    check_width(stage, length, miss)?;
    let (count, origin) = length_and_origin(stage, length);
    let double = stage.and_imm(length, u64::from(DOUBLE_LEN));
    Some((count, double, origin))
}

/// The element `index` of `view`: `None` (leaving at `miss`) past the backing or, unless the view is
/// packed (a wide backing's proof), at a hole. A double backing's element is its Number's `Value`
/// (`decode_word`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn read_element<S: Stage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let slot = match view.encoding.origin(stage) {
        Some(origin) => stage.sub(index, origin),
        None => index,
    };
    // Tagged and double views have the same address and load width. Only
    // the interpretation of a present word depends on the encoding.
    bounded(stage, view.within, view.length, slot, miss)?;
    let (_, word) = loaded_element(stage, view.values, slot);
    if !view.packed {
        guard_present(stage, word, miss)?;
    }
    let DenseEncoding::Header(header) = view.encoding else { return Some(word) };
    if view.packed {
        // A packed consumer rejects a tagged hole itself. Boxing would
        // erase the sentinel, so double reads must reject it first.
        let flag = stage.and_imm(header, u64::from(crate::heap::DOUBLE_LEN));
        let tagged = stage.eq_imm(flag, 0u32);
        let present = stage.ne_imm(word, crate::Value::DELETED.to_bits());
        let allowed = stage.any(tagged, present);
        stage.guard(allowed, miss)?;
    }
    Some(decode_word(stage, word, header))
}

/// Replaces the present element `index` of `view` with `value`, which the caller proved needs
/// no barrier log; `None` (leaving at `miss`) past the backing or at a hole, where the store
/// would add an element. A double backing takes a Number that is no int32 in place
/// (`replace_double`); any other value leaves, for the VM's store to convert or make the
/// backing generic (`ArrayElements::replace_in_place`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(test)]
pub(crate) fn replace_present<S: super::super::NumericStage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    replace_with(stage, view, index, value, miss, |_| None)
}

/// A frame may admit a known hole on a wide view. Residual accesses
/// without this proof keep the ordinary present-element guard.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn replace_with<S: super::super::NumericStage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
    hole: impl FnOnce(&mut S) -> Option<()>,
) -> Option<()> {
    let slot = match view.encoding.origin(stage) {
        Some(origin) => {
            let zero_origin = stage.eq_imm(origin, 0u32);
            let defined = stage.ne_imm(value, crate::Value::UNDEFINED.to_bits());
            let allow = stage.either(zero_origin, defined);
            stage.guard(allow, miss)?;
            stage.sub(index, origin)
        }
        None => index,
    };
    let Some(flag) = view.encoding.double(stage) else {
        return replace_wide(stage, view, slot, value, miss, hole);
    };
    let double = stage.ne_imm(flag, 0u32);
    stage.choose_leaving(
        double,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| replace_double(stage, view, slot, value, miss).map(|()| value),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| replace_wide(stage, view, slot, value, miss, |_| None).map(|()| value),
    )?;
    Some(())
}

/// `replace_present` of a view whose backing is wide.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn replace_wide<S: Stage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
    hole: impl FnOnce(&mut S) -> Option<()>,
) -> Option<()> {
    let (address, old) = if view.within {
        loaded_element(stage, view.values, index)
    } else {
        packed_element(stage, view.values, view.length, index, miss)?
    };
    let present = stage.ne_imm(old, crate::Value::DELETED.to_bits());
    if stage.known(present) == Some(false) {
        hole(stage)?;
    } else {
        stage.guard(present, miss)?;
    }
    if view.uncounted {
        replace_uncounted_element(stage, address, value);
    } else {
        replace_element(stage, view.values, address, old, value);
    }
    Some(())
}

/// `replace_present` of a view whose backing is double (`heap::DOUBLE_LEN`): a Number that is
/// no int32 (`value::is_double`) is its double's bits, NaN canonical, which is the very word the
/// backing holds for it (`array_elements::double_word`), so the store writes the value's word; an
/// int32 writes its binary64 when 0-based (`origin == 0`), as the VM's store does
/// (`ArrayElements::replace_encoded_in_place`), so a whole Number (`i * 0.5` at an even `i`) stays
/// in the compiled store. A 1-based double backing leaves for int32 so it widens instead of
/// coercing integer to float. A present element is replaced, so the backing's count (of holes)
/// stays. Any other value leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn replace_double<S: super::super::NumericStage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    index: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let (double, int) = super::super::value::number_classes(stage, value);
    let number = match view.encoding.origin(stage) {
        Some(origin) => {
            let zero_origin = stage.eq_imm(origin, 0u32);
            let allow_int = stage.both(int, zero_origin);
            stage.either(double, allow_int)
        }
        None => stage.either(double, int),
    };
    stage.guard(number, miss)?;
    bounded(stage, view.within, view.length, index, miss)?;
    let (address, old) = loaded_element(stage, view.values, index);
    let present = stage.ne_imm(old, crate::Value::DELETED.to_bits());
    stage.guard(present, miss)?;
    store_replacement(stage, int, address, value);
    Some(())
}

/// Stores a replaced element: an integer is widened to a double first, any other value as is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_replacement<S: super::super::NumericStage>(
    stage: &mut S,
    int: S::Cond,
    address: S::Word,
    value: S::Word,
) {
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
}
