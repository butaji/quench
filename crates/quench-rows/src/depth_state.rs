//! Depth as typestate: a unit's depth is a type, and the one decision that moves it is `Gate::next`.
//!
//! - `DepthLevel` (sealed) is implemented by the depth markers `Zero`, `Stencil`, `Full` and `Closed`, and by `AnyDepth`,
//!   the marker of a memo whose keys carry their own depth (`memo::Memo<(K, Depth), AnyDepth, R>`).
//! - `CapLevel` (sealed) is implemented by the cap markers `NoJit`, `BJit`, `UJit` and `Compile`. `Capped<C>` is a
//!   run's cap as a type; `CapFor` is a run's cap resolved once from its `DepthCap` by one match and stored.
//!   `Admits<C>` says a depth is at most cap `C`.
//! - `At<Zero>` is a unit with no installed residual: the state every unit starts in. It carries no cost unit; the
//!   promotion takes the `Gate` of the unit it prices with, so a unit's cost is named where it is decided.
//! - `At::promote` decides the next depth with a `Gate` (the unit's cached thresholds) and names the outcome in the type.
//!   An installed `Live<Stencil>` promotes through `Live::promote`, which keeps its stencil under a pending full residual
//!   (`Layered`), so a retired full residual falls back to the stencil it still has.
//! - `Pending<D>` is a decided promotion, not yet installed. `install` consumes it under a cap that admits `D`, and
//!   mints a `Live<D>`. Nothing turns a `Live` back into a `Pending`.
//! - `Layered::retire` names the deepest depth the unit still stands at: `Retired::Stencil` where the stencil it kept is
//!   still installed, `Retired::Zero` where no facts remain.
//!
//! These are tokens, not residuals: a `Live` or `Layered` records that a residual is installed at its depth, and the
//! residual itself is held by the memo that owns the code. `Pending`, `Live` and `Layered` have no public constructor,
//! so these functions are the only way to make them.

use core::marker::PhantomData;

use crate::cost::{Gate, Runs};
use crate::depth::{Depth, DepthCap};

mod sealed {
    pub trait Sealed {}
}

/// A depth marker: a type standing for one `Depth`, or for every depth at once (`AnyDepth`).
pub trait DepthLevel: sealed::Sealed {}

/// A cap marker: a type standing for one `DepthCap`.
pub trait CapLevel: sealed::Sealed {
    const CAP: Depth;
}

/// `D` is at most cap `C`: the depth a run under `C` may use.
pub trait Admits<C: CapLevel>: DepthLevel {}

macro_rules! depth_marker {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $name;
        impl sealed::Sealed for $name {}
        impl DepthLevel for $name {}
    };
}

macro_rules! cap_marker {
    ($name:ident, $depth:expr) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $name;
        impl sealed::Sealed for $name {}
        impl CapLevel for $name {
            const CAP: Depth = $depth;
        }
    };
}

macro_rules! admits {
    ($depth:ty => $($cap:ty),+) => {
        $(impl Admits<$cap> for $depth {})+
    };
}

depth_marker!(Zero);
depth_marker!(Stencil);
depth_marker!(Full);
depth_marker!(Closed);
// The depth marker of a memo whose entries are keyed by their depth: it names no single depth, so it is no `Admits`.
depth_marker!(AnyDepth);

cap_marker!(NoJit, Depth::Zero);
cap_marker!(BJit, Depth::Stencil);
cap_marker!(UJit, Depth::Full);
cap_marker!(Compile, Depth::Closed);

admits!(Zero => NoJit, BJit, UJit, Compile);
admits!(Stencil => BJit, UJit, Compile);
admits!(Full => UJit, Compile);
admits!(Closed => Compile);

/// A run's cap as a type: the cap `C`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capped<C: CapLevel>(PhantomData<C>);

impl<C: CapLevel> Default for Capped<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C: CapLevel> Capped<C> {
    /// The cap `C`, as a value.
    pub const fn new() -> Self {
        Self(PhantomData)
    }

    /// The `DepthCap` this type stands for.
    pub const fn cap(self) -> DepthCap {
        DepthCap(C::CAP)
    }
}

/// A run's cap resolved once from its `DepthCap` (`CapFor::of`) and stored for the run; its promotions dispatch on the
/// marker it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapFor {
    NoJit(Capped<NoJit>),
    BJit(Capped<BJit>),
    UJit(Capped<UJit>),
    Compile(Capped<Compile>),
}

impl CapFor {
    /// The one match that turns a process's `DepthCap` into its typed cap.
    pub fn of(cap: DepthCap) -> Self {
        match cap.0 {
            Depth::Zero => Self::NoJit(Capped::new()),
            Depth::Stencil => Self::BJit(Capped::new()),
            Depth::Full => Self::UJit(Capped::new()),
            Depth::Closed => Self::Compile(Capped::new()),
        }
    }

    /// The `DepthCap` the run is under.
    pub fn cap(self) -> DepthCap {
        match self {
            Self::NoJit(cap) => cap.cap(),
            Self::BJit(cap) => cap.cap(),
            Self::UJit(cap) => cap.cap(),
            Self::Compile(cap) => cap.cap(),
        }
    }
}

/// A unit running at depth `Zero` with no installed residual: where every unit starts, and where it returns when
/// its residuals are retired and none remain.
#[derive(Debug, PartialEq, Eq)]
pub struct At<D: DepthLevel> {
    _depth: PhantomData<D>,
}

/// A promotion decided from `Zero`: the unit stays, or it moves to stencils, or straight to full facts (the skip).
#[derive(Debug, PartialEq, Eq)]
pub enum FromZero {
    Stay(At<Zero>),
    Stencil(Pending<Stencil>),
    Full(Pending<Full>),
}

/// A promotion decided from an installed stencil: the unit keeps its stencil residual, or it moves to full facts
/// and keeps the stencil under them (`Layered`).
#[derive(Debug, PartialEq, Eq)]
pub enum FromStencil {
    Stay(Live<Stencil>),
    Full(Pending<Full>, Live<Stencil>),
}

/// A promotion decided and not yet installed: the unit's code at depth `D` is to be compiled.
#[derive(Debug, PartialEq, Eq)]
pub struct Pending<D: DepthLevel> {
    _depth: PhantomData<D>,
}

/// An installed residual at depth `D`. Only `install` mints one (or `Live::promote`'s stencil it keeps).
#[derive(Debug, PartialEq, Eq)]
pub struct Live<D: DepthLevel> {
    _depth: PhantomData<D>,
}

/// An installed full residual with the stencil residual below it, kept while the full one is installed: retiring the
/// full residual leaves the unit at the stencil where the stencil is still valid.
#[derive(Debug, PartialEq, Eq)]
pub struct Layered {
    _full: Live<Full>,
    stencil: Option<Live<Stencil>>,
}

/// Where a retired full residual leaves its unit: at the stencil it kept, or at zero facts.
#[derive(Debug, PartialEq, Eq)]
pub enum Retired {
    Stencil(Live<Stencil>),
    Zero(At<Zero>),
}

impl<D: DepthLevel> Pending<D> {
    fn new() -> Self {
        Self { _depth: PhantomData }
    }
}

impl<D: DepthLevel> Live<D> {
    fn new() -> Self {
        Self { _depth: PhantomData }
    }
}

impl At<Zero> {
    /// A unit at the interpreter's depth, where every unit starts.
    pub const fn start() -> Self {
        Self { _depth: PhantomData }
    }

    /// The one decision from `Zero` after `runs` entries, under the run's cap (`Gate::next`, skip rule included).
    #[inline]
    pub fn promote(self, gate: &Gate, runs: Runs, cap: CapFor) -> FromZero {
        match gate.next(Depth::Zero, runs, cap.cap()) {
            Depth::Stencil => FromZero::Stencil(Pending::new()),
            Depth::Full => FromZero::Full(Pending::new()),
            Depth::Zero | Depth::Closed => FromZero::Stay(self),
        }
    }
}

/// Installs `pending`'s residual at its depth: the token of a residual the memo now holds. The cap `C` must admit `D`,
/// so a residual at a depth the run's cap does not allow does not type.
pub fn install<C, D>(_pending: Pending<D>, _cap: Capped<C>) -> Live<D>
where
    C: CapLevel,
    D: DepthLevel + Admits<C>,
{
    Live::new()
}

impl Live<Stencil> {
    /// The one decision from an installed stencil after `runs` entries, under the run's cap. A promotion to full facts keeps
    /// this stencil installed under the pending one.
    #[inline]
    pub fn promote(self, gate: &Gate, runs: Runs, cap: CapFor) -> FromStencil {
        match gate.next(Depth::Stencil, runs, cap.cap()) {
            Depth::Full => FromStencil::Full(Pending::new(), self),
            Depth::Zero | Depth::Stencil | Depth::Closed => FromStencil::Stay(self),
        }
    }

    /// Retires the stencil residual: the unit is at zero facts, to be decided again from there.
    pub fn retire(self) -> At<Zero> {
        At::start()
    }
}

impl Live<Full> {
    /// Installs the full residual over `stencil`, the residual it was promoted from (`FromStencil::Full`), if any.
    pub fn over(self, stencil: Option<Live<Stencil>>) -> Layered {
        Layered { _full: self, stencil }
    }
}

impl Layered {
    /// Retires the full residual: the unit is at the deepest depth still valid for the facts that remain (the kept
    /// stencil), or at zero facts where none remain.
    pub fn retire(self) -> Retired {
        match self.stencil {
            Some(stencil) => Retired::Stencil(stencil),
            None => Retired::Zero(At::start()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::{CALIBRATED, DependencyClass, Gate, IrPerByte, PER_MILLE, Prices, Unit};

    fn prices() -> Prices {
        Prices { lambda: IrPerByte::measured_milli(43 * PER_MILLE), mu_milli: PER_MILLE, p_permille: [0; DependencyClass::COUNT] }
    }

    #[test]
    fn a_cap_resolves_to_its_own_marker() {
        assert_eq!(CapFor::of(DepthCap::DEFAULT), CapFor::UJit(Capped::new()));
        assert_eq!(CapFor::of(DepthCap::NO_JIT).cap(), DepthCap::NO_JIT);
        assert_eq!(CapFor::of(DepthCap::COMPILE).cap(), DepthCap::COMPILE);
    }

    #[test]
    fn a_full_residual_retires_to_the_stencil_it_kept() {
        let unit = Unit::body(10, DependencyClass::Shape);
        let stencil = install(Pending::<Stencil>::new(), Capped::<BJit>::new());
        let FromStencil::Full(pending, stencil) =
            stencil.promote(&Gate::of(&CALIBRATED, &prices(), unit), Runs::MAX, CapFor::UJit(Capped::new()))
        else {
            panic!("a stencil with many runs promotes to full facts");
        };
        let full = install(pending, Capped::<UJit>::new());
        assert_eq!(full.over(Some(stencil)).retire(), Retired::Stencil(Live::new()));
    }

    #[test]
    fn a_full_residual_without_a_stencil_retires_to_zero() {
        let full = install(Pending::<Full>::new(), Capped::<UJit>::new());
        assert_eq!(full.over(None).retire(), Retired::Zero(At::start()));
    }

    #[test]
    fn the_cost_layer_decides_the_outcome_under_the_cap() {
        let unit = Unit::body(100, DependencyClass::Callee);
        let gate = Gate::of(&CALIBRATED, &prices(), unit);
        let stays = At::<Zero>::start().promote(&gate, Runs::ZERO, CapFor::UJit(Capped::new()));
        assert!(matches!(stays, FromZero::Stay(_)));
        let stencil = At::<Zero>::start().promote(&gate, Runs::MAX, CapFor::BJit(Capped::new()));
        assert!(matches!(stencil, FromZero::Stencil(_)));
    }
}
