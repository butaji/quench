//! Facts as typed proofs (S1.5): the words a numeric row takes as an int32 or a binary64 operand.
//!
//! A numeric row computes only on an `Int32` or a `Float64`, never on a bare word. Each is an
//! instantiation of `Proved<W, T>` (`carrier`), so a word becomes proved in only these ways:
//! - `guard`: the single staged guard, the same in every projection: the tag test of a tagged
//!   word, leaving at the frame's miss edge (`checked` is its concrete form). Every constructor that
//!   tests takes a `&FactEdge` (`fact_edge`), which only an edge event holds: the core cannot test.
//! - `by_fact`: a `Held` token the edge minted (`quench_edge::Held`) for this word: a test the edge ran
//!   (`Held::from_test`), a code dependency (`Held::from_dependency`) or a pinned home (`Held::pinned`).
//!   No test runs here, and none is needed: the held word is the proof.
//! - a row's own result (`pub(crate)` constructors), and a constant the row folds (`constant`).


use super::machine::Machine;
use super::{NumericStage, Stage};
use quench_facts::fact_edge::FactEdge;
use quench_edge as edge;
pub use quench_edge::{Pinned, Tested};

#[path = "proof/arrays.rs"]
mod arrays;
#[path = "proof/carrier.rs"]
mod carrier;
#[path = "proof/numeric_guards.rs"]
mod numeric_guards;
#[path = "proof/word_guards.rs"]
mod word_guards;
pub use arrays::ArrayRecord;
#[cfg(not(stencil_build))]
pub use carrier::{DependencyStore, Held};
pub use carrier::{FactToken, Implies, ProofTag, Proved, tag};

/// The low 32 bits of an int32, proved; the stage's word otherwise.
pub type Int32<W> = Proved<W, tag::Int32>;

/// The IEEE bits of a binary64, proved.
pub type Float64<W> = Proved<W, tag::Float64>;

impl<W: Copy, T: ProofTag> Proved<W, T> {
    /// Re-express the same proved word in another stage while preserving its proof tag.
    #[inline]
    pub(super) fn map<U: Copy>(self, f: impl FnOnce(W) -> U) -> Proved<U, T> {
        Proved::new_proved(f(self.word()))
    }
}

impl<W: Copy> Int32<W> {
    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    pub(crate) fn add<S: NumericStage<Word = W>>(self, stage: &mut S, rhs: Self) -> Self {
        Self::of_row(stage.int_wrapping(crate::vm::operations::NumberArithmetic::Add, self.word(), rhs.word()))
    }

    /// The int32 a held token proved: its word, no test runs.
    #[inline]
    pub fn by_fact(fact: edge::Held<edge::Int32, W>) -> Self {
        Proved::new_proved(fact.into_word())
    }
    /// A word a staged row computed as an int32 (a ToInt32 by the stage's own conversion).
    #[inline]
    pub(crate) fn of_row(word: W) -> Self {
        Proved::new_proved(word)
    }
    /// The single int32 guard: `tagged` is an int-tagged word, else leave at `miss`; its low half.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn guard<S: NumericStage<Word = W>>(
        stage: &mut S,
        tagged: W,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        let int = super::value::is_kind(stage, tagged, super::value::Kind::Int32);
        stage.guard(int, miss)?;
        Some(Proved::new_proved(stage.narrow(tagged)))
    }
    /// The int32 constant `value`, folded into `stage`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn constant<S: NumericStage<Word = W>>(stage: &mut S, value: i32) -> Self {
        Proved::new_proved(stage.i32_constant(value))
    }
    /// ToInt32 of a proved binary64 by the stage's own conversion (`NumericStage::to_int32`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn truncating<S: NumericStage<Word = W>>(
        stage: &mut S,
        number: Float64<W>,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        stage.to_int32(number.into_word(), miss).map(Proved::new_proved)
    }
}

impl<W: Copy> Float64<W> {
    /// The binary64 a held token proved: its word, no test runs.
    #[inline]
    pub fn by_fact(fact: edge::Held<edge::Number, W>) -> Self {
        Proved::new_proved(fact.into_word())
    }
    /// A word a staged row computed as a binary64.
    #[inline]
    pub(crate) fn of_row(word: W) -> Self {
        Proved::new_proved(word)
    }
    /// The binary64's word, moved out.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn into_word(self) -> W {
        self.0
    }
    /// The single Number guard: a double word is its own bits, an int-tagged word widens, and any
    /// other word leaves at `miss`. The double test comes first, as `Value::as_number` orders it:
    /// by the shifted tag field, or (`NumericStage::ORDERED_FIRST`) by the word read as a binary64
    /// being ordered, which only a double's bits are, the NaN space's words then sorted by tag.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn guard<S: NumericStage<Word = W>>(
        stage: &mut S,
        tagged: W,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        if S::ORDERED_FIRST {
            return Self::guard_ordered_first(stage, tagged, miss);
        }
        let (double, int) = super::value::number_classes(stage, tagged);
        stage
            .choose_leaving(
                double,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| Some(stage.f64_from_bits(tagged)),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| {
                    stage.guard(int, miss)?;
                    let low = stage.narrow(tagged);
                    Some(stage.i32_to_f64(low))
                },
            )
            .map(Proved::new_proved)
    }
    /// The binary64 constant `value`, folded into `stage`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn constant<S: NumericStage<Word = W>>(stage: &mut S, value: f64) -> Self {
        Proved::new_proved(stage.f64_constant(value))
    }
}

impl<W: Copy> Proved<W, tag::Int32> {
    /// ToInt32 of a tagged word, as a bitwise operator reads it: an int-tagged word is its int32,
    /// a Boolean its 0 or 1 (`(a < b) | 0`: `true`'s word is `false`'s with the low bit set), `undefined` and
    /// `null` 0, a Number truncates (`NumericStage::to_int32`), and any other word leaves at `miss`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn guard_truncating<S: NumericStage<Word = W>>(
        stage: &mut S,
        tagged: W,
        miss: S::Miss,
        edge: &FactEdge<'_>,
    ) -> Option<Self>
    where
        S::Miss: Copy,
    {
        let int = super::value::is_kind(stage, tagged, super::value::Kind::Int32);
        stage
            .choose_leaving(
                int,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| Some(stage.narrow(tagged)),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| {
                    let boolean = super::value::is_kind(stage, tagged, super::value::Kind::Boolean);
                    stage.choose_leaving(
                        boolean,
                        #[cfg_attr(not(quench_unoptimized), inline(always))]
                        |stage| Self::truncating_bit(stage, tagged),
                        #[cfg_attr(not(quench_unoptimized), inline(always))]
                        |stage| {
                            let (undefined, null) = (
                                super::value::is_kind(stage, tagged, super::value::Kind::Undefined),
                                super::value::is_kind(stage, tagged, super::value::Kind::Null),
                            );
                            let nullish = stage.any(undefined, null);
                            Self::truncating_nullish(stage, tagged, nullish, miss, edge)
                        },
                    )
                },
            )
            .map(Proved::new_proved)
    }
}

impl<W: Copy> Float64<W> {
    /// The binary64 of the word a held Number token proved (a pinned double a spill wrote canonical): an
    /// int-tagged word widens, any other is its own double. The decode reads the representation only; the
    /// proof is the token's, so no word leaves, unlike `guard`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn of_number<S: NumericStage<Word = W>>(stage: &mut S, fact: edge::Held<edge::Number, W>) -> Self {
        let tagged = fact.into_word();
        let int = super::value::is_kind(stage, tagged, super::value::Kind::Int32);
        let low = stage.narrow(tagged);
        let widened = stage.i32_to_f64(low);
        let double = stage.f64_from_bits(tagged);
        Proved::new_proved(stage.select(int, widened, double))
    }
    /// The binary64 an int32 is.
    #[inline]
    pub fn of_int<S: NumericStage<Word = W>>(stage: &mut S, int: Int32<W>) -> Self {
        Proved::new_proved(stage.i32_to_f64(int.0))
    }
}

impl<A: Copy, B: Copy> Float64<(A, B)> {
    /// The binary64 proof of each half of a paired word: both halves keep the fact the pair held.
    #[inline]
    pub(super) fn split(self) -> (Float64<A>, Float64<B>) {
        (Proved::new_proved(self.0.0), Proved::new_proved(self.0.1))
    }
}

/// The proved operand types a stage's numeric rows take.
pub type IntOf<S> = Int32<<S as Machine>::Word>;
/// The proved binary64 operand type a stage's numeric rows take.
pub type NumberOf<S> = Float64<<S as Machine>::Word>;

/// An object record whose exact shape a guard proved (`ic::guard_shape`, `ic::guard_layout`,
/// `guard::shape`, `guard::prototype`), or a fact holds (`by_fact`): its slots are read at the
/// shape's offsets with no test of their own. The field is private, so a slot read
/// (`ic::slot_layout`, `object::proved_own_layout`) runs only past a guard or a fact.
pub type Shaped<W> = Proved<W, tag::Shaped>;

/// The region's entry guarded the receiver's exact shape and flat form (`guard::shape` at `Form::Arena`,
/// `base_region::proofs`), and a row inside the region reads under it. Only a stencil row makes one (and the
/// tests): the region's entry guard runs in another compilation unit, so no runtime code can name the fact
/// without its guard.
#[cfg(any(stencil_build, test))]
pub(crate) fn shape_entry_guard<W: Copy>(record: W) -> Shaped<W> {
    Shaped::of_guard(record)
}

/// The exact shapes a compiled unit holds under code dependencies (`StableFacts::shapes`), which
/// its publication subscribes: holding one is the only way a dependency makes a shape's token, so
/// a read under a held shape always retires with the code the moment an object leaves it. The
/// guard became the invalidation hook: the code tests nothing, the departure retires it.
#[cfg(not(stencil_build))]
pub type HeldShapes = carrier::Held<crate::bitset::BitSet, tag::Shaped>;

#[cfg(not(stencil_build))]
impl HeldShapes {
    /// Holds the shape `proof` names: the code depends on it from now on, and the token for `record`, read under it,
    /// is the proof. `None` for a proof of another fact, which no shape dependency can hold.
    #[inline]
    pub fn hold<W>(
        &mut self,
        proof: &edge::Proven<edge::SiteFact>,
        record: W,
    ) -> Option<edge::Held<edge::DirectObject, W>> {
        let edge::SiteFact::Shape(shape) = *proof.fact() else {
            return None;
        };
        self.record(shape.raw());
        Some(edge::Held::from_dependency(record, proof))
    }
}

/// The global objects' layouts a compiled unit holds under code dependencies
/// (`StableFacts::layouts`, `record_global_layout`): holding one is the only way a global
/// object's slot read gets its token, as `HeldShapes::hold` is for an object's shape.
#[cfg(not(stencil_build))]
pub type HeldLayouts = carrier::Held<std::collections::BTreeSet<crate::heap::GlobalLayoutFact>, tag::Shaped>;

#[cfg(not(stencil_build))]
impl HeldLayouts {
    /// Holds `layout`: the code depends on it from now on, and the record, read under it, is the guarded receiver.
    #[inline]
    pub fn hold<W: Copy>(&mut self, layout: crate::heap::GlobalLayoutFact, record: W) -> Shaped<W> {
        self.record(layout);
        Shaped::of_guard(record)
    }
}

impl<W: Copy> Shaped<W> {
    /// The record a held token proved of its shape; no test runs.
    #[inline]
    pub fn by_fact(fact: edge::Held<edge::DirectObject, W>) -> Self {
        Proved::new_proved(fact.into_word())
    }
    /// A record a staged guard in this module tree just tested.
    #[inline]
    pub(super) fn of_guard(record: W) -> Self {
        Proved::new_proved(record)
    }
    /// The proved record.
    #[inline]
    pub fn record(self) -> W {
        self.word()
    }
}

/// An object record whose exact shape and prototype link one guard proved together
/// (`entry::shape_link_matches`): its holder is the one a prototype-held read was folded
/// against, so the read's constant answers for it (`entry::held_constant`).
pub type Linked<W> = Proved<W, tag::Linked>;

impl<W: Copy> Proved<W, tag::Linked> {
    /// A record the shape-and-link guard just tested.
    #[inline]
    pub(super) fn of_guard(record: W) -> Self {
        Proved::new_proved(record)
    }
    /// The record's shape proof, which the link proof includes.
    #[inline]
    pub fn shaped(self) -> Shaped<W> {
        self.weaken()
    }
}

/// A typed array's elements proved for one native kind: their address, their count and the kind
/// whose element they are. A row reads or stores one at an index with the bounds test alone
/// (`Viewed::view`, then `typed_elements`' rows): the record's kind, its stamp, its attachment
/// and (to store) its unshared bytes were tested once, by the view guard (`prove_viewed`), or are
/// a code dependency holds (`HeldViews::hold`). The fields are private, so a typed access
/// runs only past that guard or that fact.
#[derive(Clone, Copy)]
pub struct Viewed<W> {
    values: W,
    length: W,
    kind: super::typed_elements::NativeKind,
}

impl<W: Copy> Viewed<W> {
    /// The view the guard in this module tree (`typed_view::prove_viewed`) just tested.
    #[inline]
    pub(super) fn of_guard(values: W, length: W, kind: super::typed_elements::NativeKind) -> Self {
        Viewed {
            values,
            length,
            kind,
        }
    }
    /// The view of kind `kind` a held token proved (its `(values, length)` words); no test runs.
    #[inline]
    pub fn by_fact(fact: edge::Held<edge::TypedView, (W, W)>, kind: super::typed_elements::NativeKind) -> Self {
        let (values, length) = fact.into_word();
        Viewed {
            values,
            length,
            kind,
        }
    }
    /// The elements' address.
    #[inline]
    pub fn values(self) -> W {
        self.values
    }
    /// The elements' count.
    #[inline]
    pub fn length(self) -> W {
        self.length
    }
    /// The kind of the elements.
    #[inline]
    pub fn kind(self) -> super::typed_elements::NativeKind {
        self.kind
    }
    /// The access form the element rows take: this kind, the index still to bound.
    #[inline]
    pub fn view(self) -> super::typed_elements::TypedView<W> {
        super::typed_elements::TypedView {
            values: self.values,
            length: self.length,
            kind: super::typed_elements::ViewKind::Static(self.kind),
            within: false,
        }
    }
}

/// The loop's entry proved the view once (`entry::entry_typed` reads what it recorded), and a row inside the
/// loop reads under it. Only a stencil row makes one.
#[cfg(stencil_build)]
pub(crate) fn typed_view_entry_guard<W: Copy>(
    words: (W, W),
    kind: super::typed_elements::NativeKind,
) -> Viewed<W> {
    Viewed::of_guard(words.0, words.1, kind)
}

/// Whether a compiled unit holds the views it proved under a code dependency
/// (`StableFacts::views`, `heap::record_typed_views`): the first change of a live view's bytes
/// (detached, resized, moved, shared) retires it. Holding is the only way a dependency makes a view's
/// token: a view proved before a call stays proved after it with no test, the call that
/// changed one having retired the code (its invalidation word, read after the call).
#[cfg(not(stencil_build))]
pub type HeldViews = carrier::Held<bool, tag::TypedView>;

#[cfg(not(stencil_build))]
impl HeldViews {
    /// Holds every view the code proved: the code depends on them from now on, and the view `(values, length)`
    /// of `kind`, read under them, is the proof.
    #[inline]
    pub fn hold<W: Copy>(&mut self, words: (W, W), kind: super::typed_elements::NativeKind) -> Viewed<W> {
        self.record(());
        Viewed::of_guard(words.0, words.1, kind)
    }
}

#[cfg(not(stencil_build))]
pub(crate) type ImmediateElement = Proved<crate::Value, tag::ImmediateElement>;

#[cfg(not(stencil_build))]
impl ImmediateElement {
    /// A value a dense backing can write without retaining a heap object.
    pub(crate) fn element(value: crate::Value, _edge: &FactEdge<'_>) -> Option<Self> {
        (value.heap_index().is_none() && !value.is_deleted()).then(|| Proved::new_proved(value))
    }
}
