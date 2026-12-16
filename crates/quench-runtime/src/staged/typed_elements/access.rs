//! The staged element rows of a typed array: the address of an element, the Number or `Value` an
//! access reads or writes, and the bounds and kind dispatch around them (`typed_read`, `typed_write`).
use super::*;

/// The address of element `index` of `values` for `kind`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn element_address<S: Stage>(
    stage: &mut S,
    values: S::Word,
    index: S::Word,
    kind: TypedArrayKind,
) -> S::Word {
    let offset = stage.mul_imm(index, kind.width() as u64);
    stage.add(values, offset)
}

/// What `access` makes of the element the kind word `kind` names, one arm per kind of `ELEMENTS`
/// in order; a kind no arm names leaves at `miss`. Unrolled: a stencil holds no kind table, only its holes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn by_word<S: Stage>(
    stage: &mut S,
    kind: S::Word,
    access: &impl Fn(&mut S, NativeKind) -> Option<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    macro_rules! arms {
        ($stage:ident; $last:literal) => {{ let named = $stage.eq_imm(kind, ELEMENTS[$last].kind as u64); $stage.guard(named, miss)?; access($stage, ELEMENTS[$last]) }};
        ($stage:ident; $first:literal $(, $rest:literal)+) => {{ let named = $stage.eq_imm(kind, ELEMENTS[$first].kind as u64);
            $stage.choose_leaving(named, #[inline(always)] |stage| access(stage, ELEMENTS[$first]), #[inline(always)] |stage| arms!(stage; $($rest),+)) }};
    }
    const { assert!(ELEMENTS.len() == 9, "one arm per native kind") };
    arms!(stage; 0, 1, 2, 3, 4, 5, 6, 7, 8)
}

/// The Number at element `index` of `values` for `native`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn read_element<S: NumericStage>(
    stage: &mut S,
    values: S::Word,
    index: S::Word,
    native: NativeKind,
) -> S::Word {
    let address = element_address(stage, values, index, native.kind);
    load_number(stage, native.element, address)
}

/// The `Value` word of element `index` of `values` for `native`: an int32-ranged integer element
/// int-tagged from its load (no float round trip), any other element's Number boxed as
/// `Value::number` boxes it (`Stage::box_number`: 3.0 is the int32 3, NaN the canonical NaN).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn read_element_value<S: NumericStage>(
    stage: &mut S,
    values: S::Word,
    index: S::Word,
    native: NativeKind,
) -> Option<S::Word> {
    if let Element::Integer(integer) = native.element
        && native.is_int32()
    {
        let address = element_address(stage, values, index, native.kind);
        let word = load_integer(stage, integer, address);
        let payload = stage.uextend32(word);
        return Some(super::super::value::int_word(stage, payload));
    }
    let number = read_element(stage, values, index, native);
    Some(stage.box_number(super::super::Float64::of_row(number)))
}

/// Stores `number` at element `index` of `values` for `native`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn write_element<S: NumericStage>(
    stage: &mut S,
    access: (S::Word, S::Word, S::Word),
    native: NativeKind,
    miss: S::Miss,
) -> Option<S::Word> {
    let (values, index, number) = access;
    let address = element_address(stage, values, index, native.kind);
    store_number(stage, native.element, address, number, miss).map(|()| number)
}

/// Continues where `index` is below the elements of `view`, which a proof of it (`TypedView::within`)
/// has made so before any run; else leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn bounded<S: Stage>(
    stage: &mut S,
    view: TypedView<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<()> {
    if view.within {
        return Some(());
    }
    let in_bounds = stage.ult(index, view.length);
    stage.guard(in_bounds, miss)
}

/// The Number at element `index` of `view`: past the elements or of a kind without a native
/// element leaves at `miss`. A kind the proof fixed is one direct arm (no closure to outline).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_read<S: NumericStage>(
    stage: &mut S,
    view: TypedView<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    bounded(stage, view, index, miss)?;
    match view.kind {
        #[cfg(not(stencil_build))]
        ViewKind::Bits(_) => None,
        ViewKind::Static(native) => Some(read_element(stage, view.values, index, native)),
        ViewKind::Dynamic(word) => by_word(
            stage,
            word,
            &#[inline(always)]
            |stage, native| Some(read_element(stage, view.values, index, native)),
            miss,
        ),
    }
}

/// `typed_read` as a `Value` word (`read_element_value`), for a frame that writes the read into a
/// value register (`ElementFrame::typed_values`): every register holds `Value::number`'s encoding,
/// so an Int32Array element reads as the int32 an array's element would.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_read_value<S: NumericStage>(
    stage: &mut S,
    view: TypedView<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    bounded(stage, view, index, miss)?;
    match view.kind {
        #[cfg(not(stencil_build))]
        ViewKind::Bits(_) => None,
        ViewKind::Static(native) => read_element_value(stage, view.values, index, native),
        ViewKind::Dynamic(word) => by_word(
            stage,
            word,
            &#[inline(always)]
            |stage, native| read_element_value(stage, view.values, index, native),
            miss,
        ),
    }
}

/// The int32 word at element `index` of `view`, where the view's kind is fixed and its elements
/// are int32s (`NativeKind::is_int32`): the load itself, with no Number made of it. Past the
/// elements leaves at `miss`; any other view reads no such word (`None`, nothing emitted).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn typed_read_integer<S: Stage>(
    stage: &mut S,
    view: TypedView<S::Word>,
    index: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let ViewKind::Static(
        native @ NativeKind {
            kind,
            element: Element::Integer(integer),
        },
    ) = view.kind
    else {
        return None;
    };
    if !native.is_int32() {
        return None;
    }
    bounded(stage, view, index, miss)?;
    let address = element_address(stage, view.values, index, kind);
    Some(load_integer(stage, integer, address))
}

/// Stores the Number `number` at element `index` of `view`: past the elements, of a kind
/// without a native element, or a ToInt32 the stage cannot make leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_write<S: NumericStage>(
    stage: &mut S,
    view: TypedView<S::Word>,
    index: S::Word,
    number: S::Word,
    miss: S::Miss,
) -> Option<()> {
    bounded(stage, view, index, miss)?;
    let access = (view.values, index, number);
    match view.kind {
        #[cfg(not(stencil_build))]
        ViewKind::Bits(_) => None,
        ViewKind::Static(native) => write_element(stage, access, native, miss),
        ViewKind::Dynamic(word) => by_word(
            stage,
            word,
            &#[inline(always)]
            |stage, native| write_element(stage, access, native, miss),
            miss,
        ),
    }
    .map(|_| ())
}

/// Stores the int32 `int` at element `index` of `view`, whose kind the proof fixed to one that
/// wraps an int32 (`NativeKind::wraps_int32`): its low bytes are the element, with no Number made
/// of it. Past the elements leaves at `miss`; another view is `typed_write`'s (nothing emitted).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_write_int<S: Stage>(
    stage: &mut S,
    view: TypedView<S::Word>,
    index: S::Word,
    int: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let ViewKind::Static(NativeKind {
        kind,
        element: Element::Integer(integer),
    }) = view.kind
    else {
        return None;
    };
    bounded(stage, view, index, miss)?;
    let address = element_address(stage, view.values, index, kind);
    store_integer(stage, integer, address, int);
    Some(())
}
