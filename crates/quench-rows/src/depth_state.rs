//! Depth as typestate: a unit's depth is a type, and the one decision that moves it is `cost::next_depth`.
//!
//! - `DepthLevel` (sealed) is implemented by the depth markers `Zero`, `Stencil`, `Full` and `Closed`.
//! - `CapLevel` (sealed) is implemented by the cap markers `NoJit`, `BJit`, `UJit` and `Compile`. `Capped<C>` is a
//!   run's cap as a type; `CapFor` is a run's cap resolved once from its `DepthCap` by one match and stored.
//!   `Admits<C>` says a depth is at most cap `C`.
//! - `At<Zero>` is a unit with no installed residual: the state every unit starts in. It carries no cost unit; the
//!   promotion takes the `Unit` it prices with, so a unit's cost is named where it is decided.
//! - `At::promote` decides the next depth with `next_depth` and names the outcome in the type. A `Stencil` residual
//!   that is installed keeps its unit through `Live<Stencil, R>::promote`, which can keep the stencil residual under
//!   the full one (`Layered`), so a retired full residual falls back to the stencil it still has.
//! - `Pending<D>` is a decided promotion, not yet installed. `install` consumes it with a residual and a cap that
//!   admits `D`, and mints a `Live<D, R>`. Nothing turns a `Live` back into a `Pending`.
//! - `Layered::retire` hands the full residual back and names the deepest depth the unit still stands at:
//!   `Retired::Stencil` where the stencil residual it kept is still valid, `Retired::Zero` where no facts remain.
//!
//! `Pending`, `Live` and `Layered` have no public constructor, so these functions are the only way to make them.

use core::marker::PhantomData;

use crate::cost::{CostTable, Prices, Unit, next_depth};
use crate::depth::{Depth, DepthCap};

mod sealed {
    pub trait Sealed {}
}

/// A depth marker: a type standing for one `Depth`.
pub trait DepthLevel: sealed::Sealed {
    const DEPTH: Depth;
}

/// A cap marker: a type standing for one `DepthCap`.
pub trait CapLevel: sealed::Sealed {
    const CAP: Depth;
}

/// `D` is at most cap `C`: the depth a run under `C` may use.
pub trait Admits<C: CapLevel>: DepthLevel {}

macro_rules! depth_marker {
    ($name:ident, $depth:expr) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $name;
        impl sealed::Sealed for $name {}
        impl DepthLevel for $name {
            const DEPTH: Depth = $depth;
        }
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

depth_marker!(Zero, Depth::Zero);
depth_marker!(Stencil, Depth::Stencil);
depth_marker!(Full, Depth::Full);
depth_marker!(Closed, Depth::Closed);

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
#[derive(Debug)]
pub enum FromStencil<S> {
    Stay(Live<Stencil, S>),
    Full(Pending<Full>, Live<Stencil, S>),
}

/// A promotion decided and not yet installed: the unit's code at depth `D` is to be compiled.
#[derive(Debug, PartialEq, Eq)]
pub struct Pending<D: DepthLevel> {
    _depth: PhantomData<D>,
}

/// An installed residual at depth `D`. Only `install` mints one (or `Live::promote`'s stencil it keeps).
#[derive(Debug)]
pub struct Live<D: DepthLevel, R> {
    residual: R,
    _depth: PhantomData<D>,
}

/// An installed full residual (`F`) with the stencil residual (`S`) below it, kept while the full one is installed:
/// retiring the full residual leaves the unit at the stencil where the stencil is still valid.
#[derive(Debug)]
pub struct Layered<S, F> {
    full: Live<Full, F>,
    stencil: Option<Live<Stencil, S>>,
}

/// Where a retired full residual leaves its unit: at the stencil it kept, or at zero facts.
#[derive(Debug)]
pub enum Retired<S> {
    Stencil(Live<Stencil, S>),
    Zero(At<Zero>),
}

impl<D: DepthLevel> Pending<D> {
    fn new() -> Self {
        Self { _depth: PhantomData }
    }
}

impl At<Zero> {
    /// A unit at the interpreter's depth, where every unit starts.
    pub const fn start() -> Self {
        Self { _depth: PhantomData }
    }

    /// The one decision from `Zero` after `runs` entries, under cap `C` (`next_depth`, skip rule included), priced as
    /// `unit`.
    pub fn promote<C: CapLevel>(
        self,
        table: &CostTable,
        prices: &Prices,
        unit: Unit,
        runs: u64,
        cap: Capped<C>,
    ) -> FromZero {
        match next_depth(table, prices, unit, Depth::Zero, runs, cap.cap()) {
            Depth::Stencil => FromZero::Stencil(Pending::new()),
            Depth::Full => FromZero::Full(Pending::new()),
            Depth::Zero | Depth::Closed => FromZero::Stay(self),
        }
    }
}

/// Installs `pending`'s residual at its depth. The cap `C` must admit `D`, so a residual at a depth the run's cap
/// does not allow does not type.
pub fn install<C, D, R>(_pending: Pending<D>, residual: R, _cap: Capped<C>) -> Live<D, R>
where
    C: CapLevel,
    D: DepthLevel + Admits<C>,
{
    Live { residual, _depth: PhantomData }
}

impl<S> Live<Stencil, S> {
    /// The one decision from an installed stencil after `runs` entries, under cap `C`, priced as `unit`. A promotion to
    /// full facts keeps this stencil residual under the pending one.
    pub fn promote<C: CapLevel>(
        self,
        table: &CostTable,
        prices: &Prices,
        unit: Unit,
        runs: u64,
        cap: Capped<C>,
    ) -> FromStencil<S> {
        match next_depth(table, prices, unit, Depth::Stencil, runs, cap.cap()) {
            Depth::Full => FromStencil::Full(Pending::new(), self),
            Depth::Zero | Depth::Stencil | Depth::Closed => FromStencil::Stay(self),
        }
    }

    /// Retires the stencil residual: it is handed back, and the unit is at zero facts, to be decided again from there.
    pub fn retire(self) -> (S, At<Zero>) {
        (self.residual, At::start())
    }
}

impl<F> Live<Full, F> {
    /// Installs the full residual over `stencil`, the residual it was promoted from (`FromStencil::Full`), if any.
    pub fn over<S>(self, stencil: Option<Live<Stencil, S>>) -> Layered<S, F> {
        Layered { full: self, stencil }
    }
}

impl<D: DepthLevel, R> Live<D, R> {
    /// The installed residual.
    pub fn residual(&self) -> &R {
        &self.residual
    }

    /// The installed residual, given up.
    pub fn into_residual(self) -> R {
        self.residual
    }
}

impl<S, F> Layered<S, F> {
    /// The installed full residual.
    pub fn residual(&self) -> &F {
        self.full.residual()
    }

    /// Retires the full residual: it is handed back, and the unit is at the deepest depth still valid for the facts
    /// that remain (the kept stencil), or at zero facts where none remain.
    pub fn retire(self) -> (F, Retired<S>) {
        let residual = self.full.into_residual();
        match self.stencil {
            Some(stencil) => (residual, Retired::Stencil(stencil)),
            None => (residual, Retired::Zero(At::start())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::{CALIBRATED, DependencyClass, PER_MILLE, Prices};

    fn prices() -> Prices {
        Prices { lambda_milli: 43 * PER_MILLE, mu_milli: PER_MILLE, p_permille: [0; DependencyClass::COUNT] }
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
        let stencil = install(Pending::<Stencil>::new(), 3u32, Capped::<BJit>::new());
        let FromStencil::Full(pending, stencil) =
            stencil.promote(&CALIBRATED, &prices(), unit, u64::MAX, Capped::<UJit>::new())
        else {
            panic!("a stencil with many runs promotes to full facts");
        };
        let full = install(pending, 7u32, Capped::<UJit>::new());
        let (residual, retired) = full.over(Some(stencil)).retire();
        assert_eq!(residual, 7);
        assert!(matches!(retired, Retired::Stencil(live) if *live.residual() == 3));
    }

    #[test]
    fn a_full_residual_without_a_stencil_retires_to_zero() {
        let full = install(Pending::<Full>::new(), 7u32, Capped::<UJit>::new());
        let (residual, retired) = full.over(None).retire();
        assert_eq!(residual, 7);
        assert!(matches!(retired, Retired::Zero(_)));
    }

    #[test]
    fn the_cost_layer_decides_the_outcome_under_the_cap() {
        let unit = Unit::body(100, DependencyClass::Callee);
        let stays = At::<Zero>::start().promote(&CALIBRATED, &prices(), unit, 0, Capped::<UJit>::new());
        assert!(matches!(stays, FromZero::Stay(_)));
        let stencil = At::<Zero>::start().promote(&CALIBRATED, &prices(), unit, u64::MAX, Capped::<BJit>::new());
        assert!(matches!(stencil, FromZero::Stencil(_)));
    }
}
