//! The words of the frame traits, paired and split: a word the inner frame returns is paired with
//! TOP (or a value the hook names), a word a hook takes is split to its inner half. The structs a
//! hook passes carry words too (`Room`, `Reached`, ...), so each has its map over its words.

use super::{Guided, GuidedCond, GuidedWord};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;
use crate::staged::call_iteration::InPlace;
use crate::staged::element_rows::ElementView;
use crate::staged::elements::DenseView;
use crate::staged::ic::Reached;
use crate::staged::invoke::{Entered, Room};
use crate::staged::object::{Layout, Packed, Slots};
use crate::staged::suspend::Suspending;
use crate::staged::typed_elements::{TypedView, ViewKind};
use crate::staged::{
    DelegationStep, Float64, Int32, IntFact, IntOf, NumberFact, NumberOf, Shaped, Stage, Step,
};

/// An inner word, paired with TOP.
pub(super) fn top<S: Stage>(word: S::Word) -> GuidedWord<S> {
    (word, AbstractValue::TOP)
}

/// An inner condition, paired with the unknown abstract condition.
pub(super) fn top_cond<S: Stage>(cond: S::Cond) -> GuidedCond<S> {
    (cond, AbstractCond::Unknown)
}

/// The inner half of a product word.
pub(super) fn inner<S: Stage>(word: GuidedWord<S>) -> S::Word {
    word.0
}

/// The inner half of a product condition.
pub(super) fn inner_cond<S: Stage>(cond: GuidedCond<S>) -> S::Cond {
    cond.0
}

/// A `Room` with `f` applied to each of its words.
pub(super) fn map_room<W, U>(room: Room<W>, mut f: impl FnMut(W) -> U) -> Room<U> {
    Room {
        cell: f(room.cell),
        top: f(room.top),
        next: f(room.next),
        shadow: f(room.shadow),
    }
}

/// An `Entered` with `f` applied to its status and result word.
pub(super) fn map_entered<W, U, M>(
    entered: Entered<W, M>,
    mut f: impl FnMut(W) -> U,
) -> Entered<U, M> {
    Entered {
        status: f(entered.status),
        word: f(entered.word),
        unfinished: entered.unfinished,
    }
}

/// A `Suspending` with `f` applied to its words.
pub(super) fn map_suspending<W, U>(
    suspending: Suspending<W>,
    mut f: impl FnMut(W) -> U,
) -> Suspending<U> {
    Suspending {
        effect: suspending.effect,
        value: f(suspending.value),
        destination: suspending.destination,
        delegated: suspending.delegated.map(&mut f),
        again: suspending.again,
    }
}

/// A `DelegationStep` with `f` applied to its words.
pub(super) fn map_delegation<W, U>(
    step: DelegationStep<W>,
    mut f: impl FnMut(W) -> U,
) -> DelegationStep<U> {
    match step {
        DelegationStep::Iterator {
            source,
            asynchronous,
        } => DelegationStep::Iterator {
            source: f(source),
            asynchronous,
        },
        DelegationStep::NextMethod { iterator } => DelegationStep::NextMethod {
            iterator: f(iterator),
        },
        DelegationStep::Next {
            iterator,
            method,
            input,
        } => DelegationStep::Next {
            iterator: f(iterator),
            method: f(method),
            input: f(input),
        },
        DelegationStep::Done { result } => DelegationStep::Done { result: f(result) },
        DelegationStep::Value { result } => DelegationStep::Value { result: f(result) },
        DelegationStep::Truthy { value } => DelegationStep::Truthy { value: f(value) },
    }
}

/// A `Step` with `f` applied to its produced word.
pub(super) fn map_step<W, U, C>(step: Step<W, C>, f: impl FnOnce(W) -> U) -> Step<U, C> {
    match step {
        Step::Value(word) => Step::Value(f(word)),
        Step::Control(control) => Step::Control(control),
        Step::Unresolved => Step::Unresolved,
    }
}

/// An `InPlace` with `f` applied to its yielded word.
pub(super) fn map_in_place<W, U>(in_place: InPlace<W>, f: impl FnOnce(W) -> U) -> InPlace<U> {
    match in_place {
        InPlace::Yielded(word) => InPlace::Yielded(f(word)),
        InPlace::Finished => InPlace::Finished,
    }
}

/// A `Shaped` record, paired with TOP.
pub(super) fn top_shaped<S: Stage>(shaped: Shaped<S::Word>) -> Shaped<GuidedWord<S>> {
    Shaped::by_fact(top::<S>(shaped.record()), shaped.fact())
}

/// A `Shaped` record's inner half.
pub(super) fn inner_shaped<S: Stage>(shaped: Shaped<GuidedWord<S>>) -> Shaped<S::Word> {
    Shaped::by_fact(shaped.record().0, shaped.fact())
}

/// A `Reached` record's words paired with TOP, its conditions with the unknown condition.
pub(super) fn top_reached<S: Stage>(
    reached: Reached<S::Word, S::Cond>,
) -> Reached<GuidedWord<S>, GuidedCond<S>> {
    Reached {
        record: top::<S>(reached.record),
        shape: reached.shape.map(top::<S>),
        inline: reached.inline.map(top_cond::<S>),
        word: reached.word.map(top::<S>),
        formed: reached.formed,
        auxiliary: reached.auxiliary.map(top::<S>),
        shaped: reached.shaped.map(top_shaped::<S>),
    }
}

/// A `Packed` record with `f` applied to its word.
fn map_packed<W, U>(packed: Packed<W>, mut f: impl FnMut(W) -> U) -> Packed<U> {
    match packed {
        Packed::Record(word) => Packed::Record(f(word)),
    }
}

/// A `Layout` with `f` on its words and `g` on its conditions.
pub(super) fn map_layout<W, C, U, D>(
    layout: Layout<W, C>,
    mut f: impl FnMut(W) -> U,
    mut g: impl FnMut(C) -> D,
) -> Layout<U, D> {
    let slots = match layout.slots {
        Slots::Packed(packed) => Slots::Packed(map_packed(packed, &mut f)),
        Slots::Flat(word) => Slots::Flat(f(word)),
        Slots::Either {
            packed,
            inline,
            flat,
        } => Slots::Either {
            packed: map_packed(packed, &mut f),
            inline: g(inline),
            flat: f(flat),
        },
        Slots::Narrow(word) => Slots::Narrow(f(word)),
    };
    Layout {
        slots,
        storage_len: layout.storage_len,
    }
}

/// A `DenseView` with `f` applied to its words.
pub(super) fn map_dense<W, U>(view: DenseView<W>, mut f: impl FnMut(W) -> U) -> DenseView<U> {
    DenseView {
        values: f(view.values),
        length: f(view.length),
        packed: view.packed,
        within: view.within,
        double: view.double.map(&mut f),
        uncounted: view.uncounted,
        origin: view.origin.map(&mut f),
    }
}

/// A `TypedView`'s kind with `f` applied to its dynamic word.
fn map_kind<W, U>(kind: ViewKind<W>, mut f: impl FnMut(W) -> U) -> ViewKind<U> {
    match kind {
        ViewKind::Static(native) => ViewKind::Static(native),
        ViewKind::Dynamic(word) => ViewKind::Dynamic(f(word)),
    }
}

/// A `TypedView` with `f` applied to its words.
pub(super) fn map_typed<W, U>(view: TypedView<W>, mut f: impl FnMut(W) -> U) -> TypedView<U> {
    TypedView {
        values: f(view.values),
        length: f(view.length),
        kind: map_kind(view.kind, &mut f),
        within: view.within,
    }
}

/// An `ElementView` with `f` applied to its words.
pub(super) fn map_element_view<W, U>(
    view: ElementView<W>,
    mut f: impl FnMut(W) -> U,
) -> ElementView<U> {
    match view {
        ElementView::Dense(dense) => ElementView::Dense(map_dense(dense, &mut f)),
        ElementView::Typed(typed) => ElementView::Typed(map_typed(typed, &mut f)),
    }
}

/// An int32 of the inner stage, its word paired with `value`.
pub(super) fn int_pair<S: Stage>(int: IntOf<S>, value: AbstractValue) -> IntOf<Guided<S>> {
    Int32::by_fact((int.word(), value), IntFact::int32_home())
}

/// A binary64 of the inner stage, its word paired with `value`.
pub(super) fn number_pair<S: Stage>(
    number: NumberOf<S>,
    value: AbstractValue,
) -> NumberOf<Guided<S>> {
    Float64::by_fact((number.word(), value), NumberFact::float64_home())
}

/// An inner word and a fact, the word paired with TOP.
pub(super) fn top_fact<S: Stage, T>(pair: Option<(S::Word, T)>) -> Option<(GuidedWord<S>, T)> {
    pair.map(|(word, fact)| (top::<S>(word), fact))
}
