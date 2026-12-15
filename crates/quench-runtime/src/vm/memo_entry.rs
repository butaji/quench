//! A function's memo entry: the one home of its depth (`DepthState`), its cost fact (`Pays`) and the thresholds its
//! decision reads (`Priced`, a cache). The depth moves only through `quench_rows::depth_state`; the decision that
//! moves it is `Gate::next`, reached by `decide`.
//!
//! A decided promotion is a `Promotion` until it is begun (`Promotion::begin`, with the work its compile is in flight
//! under) or given up (`Promotion::abandon`). The memo's `Compiling` state holds exactly the begun ones.

use quench_rows::cost::{CostTable, Gate, Prices, Runs, Unit};
use quench_rows::depth::{Depth, DepthCap};
use quench_rows::depth_state::{
    At, CapLevel, Capped, Full, FromStencil, FromZero, Layered, Live, Pending, Retired, Stencil, Zero, install,
    Admits,
};

/// A function's depth: the residuals it holds, `S` at stencils and `F` at full facts, and `W`, the work of the
/// compile in flight.
pub enum DepthState<S, F, W = ()> {
    /// No residual installed: where every function starts, and where a retired residual leaves it.
    Zero(At<Zero>),
    /// A promotion decided and begun: its compile is in flight under `W`.
    Compiling(Compiling<S, W>),
    /// A stencil residual installed.
    Stencil(Live<Stencil, S>),
    /// A full residual installed, over the stencil it was promoted from where one is kept.
    Full(Layered<S, F>),
}

/// A begun promotion: the depth it compiles to, and the work its compile is in flight under.
pub struct Compiling<S, W> {
    target: Target<S>,
    work: W,
}

impl<S, W> Compiling<S, W> {
    /// Whether the compile is the full promotion (`Target::Full`).
    pub fn is_full(&self) -> bool {
        matches!(self.target, Target::Full(..))
    }
}

/// The depth a decided promotion compiles to. A full promotion from an installed stencil keeps that stencil live
/// under the pending full residual.
enum Target<S> {
    Stencil(Pending<Stencil>),
    Full(Pending<Full>, Option<Live<Stencil, S>>),
}

/// A promotion decided and not yet begun: its target, and the memo's facts that `begin` and `abandon` restore.
pub struct Promotion<S> {
    target: Target<S>,
    pays: Pays,
    priced: Option<Priced>,
}

/// The outcome of a decision: the memo stays as it was, or it decided a promotion.
pub enum Decided<S, F, W> {
    Settled(MemoEntry<S, F, W>),
    Compile(Promotion<S>),
}

/// The cost fact of a function: whether promoting it pays, and the entries after which it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pays {
    /// Not priced yet.
    Unknown,
    /// Does not pay: it pays after `threshold` entries, `Runs::MAX` where no entry count repays it (`cost::threshold`).
    No { threshold: Runs },
    /// Pays.
    Yes,
}

/// A residual handed back by a retirement: the stencil or the full one.
pub enum Residual<S, F> {
    Stencil(S),
    Full(F),
}

/// The thresholds of a unit at some prices (`Gate`), with the unit and prices they were computed at. Derived state:
/// a function of `(table, prices, unit)`, where the table is the process's calibration and fixed. `decide` reuses it
/// while the unit and the prices hold, and recomputes it when either changes.
#[derive(Clone, Copy, Debug)]
pub struct Priced {
    unit: Unit,
    prices: Prices,
    gate: Gate,
}

impl Priced {
    fn matches(&self, prices: &Prices, unit: Unit) -> bool {
        self.unit == unit && self.prices == *prices
    }

    /// The thresholds of `unit` at `prices`: `cache` where it was computed at these, else recomputed.
    fn reuse(cache: Option<Self>, table: &CostTable, prices: &Prices, unit: Unit) -> Self {
        match cache {
            Some(priced) if priced.matches(prices, unit) => priced,
            _ => Self { unit, prices: *prices, gate: Gate::of(table, prices, unit) },
        }
    }
}

/// The memo entry of one function.
pub struct MemoEntry<S, F, W = ()> {
    state: DepthState<S, F, W>,
    pays: Pays,
    priced: Option<Priced>,
}

impl<S, F, W> MemoEntry<S, F, W> {
    /// An unpriced entry at depth zero.
    pub const fn start() -> Self {
        Self { state: DepthState::Zero(At::start()), pays: Pays::Unknown, priced: None }
    }

    /// The function's depth.
    pub fn state(&self) -> &DepthState<S, F, W> {
        &self.state
    }

    /// The work of a begun compile; `None` where no compile is in flight.
    pub fn work(&self) -> Option<&W> {
        match &self.state {
            DepthState::Compiling(compiling) => Some(&compiling.work),
            DepthState::Zero(_) | DepthState::Stencil(_) | DepthState::Full(_) => None,
        }
    }

    /// The work of a begun compile, to be advanced in place; `None` where no compile is in flight.
    pub fn work_mut(&mut self) -> Option<&mut W> {
        match &mut self.state {
            DepthState::Compiling(compiling) => Some(&mut compiling.work),
            DepthState::Zero(_) | DepthState::Stencil(_) | DepthState::Full(_) => None,
        }
    }

    /// Whether a function's promotion does not pay at any entry count.
    pub fn is_refused(&self) -> bool {
        matches!(self.pays, Pays::No { .. })
    }

    /// Whether the function has a residual installed at stencil or full depth.
    pub fn is_installed(&self) -> bool {
        matches!(self.state, DepthState::Stencil(_) | DepthState::Full(_))
    }

    /// Records that the function's promotion never pays: its bytecode shape has no tier, so no entry count repays a
    /// compile.
    pub fn refuse(self) -> Self {
        Self { pays: Pays::No { threshold: Runs::MAX }, ..self }
    }

    /// A settled decision can leave the entire entry in place. Only the thresholds are
    /// cached. Runs and cap are live inputs even on a cache hit. A changed quote or a
    /// transition goes through the owning decision so only it can mint a pending depth.
    pub(super) fn stays(&self, prices: &Prices, unit: Unit, runs: Runs, cap: DepthCap) -> bool {
        if self.is_refused() {
            return true;
        }
        let at = match self.state {
            DepthState::Zero(_) => Depth::Zero,
            DepthState::Stencil(_) => Depth::Stencil,
            DepthState::Full(_) | DepthState::Compiling(_) => return true,
        };
        self.priced.as_ref().is_some_and(|priced| {
            priced.matches(prices, unit) && priced.gate.next(at, runs, cap) == at
        })
    }

    /// The one decision from the function's depth after `runs` entries, under cap `C`, priced as `unit`. A refused
    /// function, or one whose depth is compiling or full, does not move. The thresholds are reused while `unit` and
    /// `prices` hold (`Priced::reuse`).
    pub fn decide<C: CapLevel>(
        self,
        table: &CostTable,
        prices: &Prices,
        unit: Unit,
        runs: Runs,
        cap: Capped<C>,
    ) -> Decided<S, F, W> {
        if self.is_refused() {
            return Decided::Settled(self);
        }
        let priced = Priced::reuse(self.priced, table, prices, unit);
        let gate = priced.gate;
        let priced = Some(priced);
        let Self { state, pays, .. } = self;
        match state {
            DepthState::Zero(at) => match at.promote(&gate, runs, cap) {
                FromZero::Stay(at) => settled(DepthState::Zero(at), pays, priced),
                FromZero::Stencil(pending) => {
                    Decided::Compile(Promotion { target: Target::Stencil(pending), pays, priced })
                }
                FromZero::Full(pending) => {
                    Decided::Compile(Promotion { target: Target::Full(pending, None), pays, priced })
                }
            },
            DepthState::Stencil(live) => match live.promote(&gate, runs, cap) {
                FromStencil::Stay(live) => settled(DepthState::Stencil(live), pays, priced),
                FromStencil::Full(pending, stencil) => {
                    Decided::Compile(Promotion { target: Target::Full(pending, Some(stencil)), pays, priced })
                }
            },
            state => settled(state, pays, priced),
        }
    }

    /// Splits a begun compile off its memo: its work, and the promotion it is in flight as. Any other depth is
    /// returned as is.
    pub fn detach(self) -> Result<(W, Promotion<S>), Self> {
        let Self { state, pays, priced } = self;
        match state {
            DepthState::Compiling(Compiling { target, work }) => Ok((work, Promotion { target, pays, priced })),
            state => Err(Self { state, pays, priced }),
        }
    }

    /// Gives up a begun compile, which leaves the function where it stood before its decision (`Promotion::abandon`).
    /// Any other depth is returned as is.
    pub fn abandon(self) -> Self {
        match self.detach() {
            Ok((_, promotion)) => promotion.abandon(),
            Err(memo) => memo,
        }
    }

    /// Installs the stencil residual a begun stencil compile made (`Promotion::install_stencil`). Any other depth
    /// hands the residual back.
    pub fn install_stencil<C: CapLevel>(self, residual: S, cap: Capped<C>) -> Result<Self, (Self, S)>
    where
        Stencil: Admits<C>,
    {
        match self.detach() {
            Ok((work, promotion)) => promotion
                .install_stencil(residual, cap)
                .map_err(|(promotion, residual)| (promotion.begin(work), residual)),
            Err(memo) => Err((memo, residual)),
        }
    }

    /// Installs the full residual a begun full compile made, over the stencil it kept (`Promotion::install_full`).
    /// Any other depth hands the residual back.
    pub fn install_full<C: CapLevel>(self, residual: F, cap: Capped<C>) -> Result<Self, (Self, F)>
    where
        Full: Admits<C>,
    {
        match self.detach() {
            Ok((work, promotion)) => promotion
                .install_full(residual, cap)
                .map_err(|(promotion, residual)| (promotion.begin(work), residual)),
            Err(memo) => Err((memo, residual)),
        }
    }

    /// Retires the installed residual, handing it back. A stencil leaves the function at zero facts; a full residual
    /// leaves it at the stencil it kept, or at zero facts. A function with no residual installed is returned as is.
    pub fn retire(self) -> Result<(Residual<S, F>, Self), Self> {
        let Self { state, pays, priced } = self;
        match state {
            DepthState::Stencil(live) => {
                let (residual, at) = live.retire();
                Ok((Residual::Stencil(residual), Self { state: DepthState::Zero(at), pays, priced }))
            }
            DepthState::Full(layered) => {
                let (residual, retired) = layered.retire();
                let state = match retired {
                    Retired::Stencil(live) => DepthState::Stencil(live),
                    Retired::Zero(at) => DepthState::Zero(at),
                };
                Ok((Residual::Full(residual), Self { state, pays, priced }))
            }
            state => Err(Self { state, pays, priced }),
        }
    }
}

impl<S> Promotion<S> {
    /// Begins the compile with `work` in flight: the memo is `Compiling`.
    pub fn begin<F, W>(self, work: W) -> MemoEntry<S, F, W> {
        let Self { target, pays, priced } = self;
        MemoEntry { state: DepthState::Compiling(Compiling { target, work }), pays, priced }
    }

    /// Gives the compile up, leaving the function at the depth it held before the decision: zero facts, or the
    /// stencil a full compile kept.
    pub fn abandon<F, W>(self) -> MemoEntry<S, F, W> {
        let Self { target, pays, priced } = self;
        let state = match target {
            Target::Stencil(_) | Target::Full(_, None) => DepthState::Zero(At::start()),
            Target::Full(_, Some(stencil)) => DepthState::Stencil(stencil),
        };
        MemoEntry { state, pays, priced }
    }

    /// Installs the stencil residual a stencil promotion decided. Any other target hands the residual back.
    pub fn install_stencil<F, W, C: CapLevel>(self, residual: S, cap: Capped<C>) -> Result<MemoEntry<S, F, W>, (Self, S)>
    where
        Stencil: Admits<C>,
    {
        let Self { target, pays, priced } = self;
        match target {
            Target::Stencil(pending) => {
                let state = DepthState::Stencil(install(pending, residual, cap));
                Ok(MemoEntry { state, pays, priced })
            }
            target => Err((Self { target, pays, priced }, residual)),
        }
    }

    /// Installs the full residual a full promotion decided, over the stencil it kept. Any other target hands the
    /// residual back.
    pub fn install_full<F, W, C: CapLevel>(self, residual: F, cap: Capped<C>) -> Result<MemoEntry<S, F, W>, (Self, F)>
    where
        Full: Admits<C>,
    {
        let Self { target, pays, priced } = self;
        match target {
            Target::Full(pending, stencil) => {
                let state = DepthState::Full(install(pending, residual, cap).over(stencil));
                Ok(MemoEntry { state, pays, priced })
            }
            target => Err((Self { target, pays, priced }, residual)),
        }
    }
}

impl<S, F> Decided<S, F, ()> {
    /// The memo after a decision whose compile runs at once, with no work to hold: a function body's, which the lane
    /// installs when it is published.
    pub fn started(self) -> MemoEntry<S, F, ()> {
        match self {
            Decided::Settled(memo) => memo,
            Decided::Compile(promotion) => promotion.begin(()),
        }
    }
}

/// A settled decision: the memo at `state`, its facts and the thresholds it priced with.
fn settled<S, F, W>(state: DepthState<S, F, W>, pays: Pays, priced: Option<Priced>) -> Decided<S, F, W> {
    Decided::Settled(MemoEntry { state, pays, priced })
}

#[cfg(test)]
mod tests;
