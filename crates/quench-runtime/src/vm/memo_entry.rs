//! A function's memo entry: the one home of its depth (`DepthState`) and its cost fact (`Pays`). The depth moves only
//! through `quench_rows::depth_state`; the decision that moves it is `cost::next_depth`, reached by `decide`.

use quench_rows::cost::{CostTable, Prices, Unit};
use quench_rows::depth_state::{
    At, CapLevel, Capped, Full, FromStencil, FromZero, Layered, Live, Pending, Retired, Stencil, Zero, install,
    Admits,
};

/// A function's depth: the residuals it holds, `S` at stencils and `F` at full facts.
pub enum DepthState<S, F> {
    /// No residual installed: where every function starts, and where a retired residual leaves it.
    Zero(At<Zero>),
    /// A promotion decided and not yet installed.
    Compiling(Compiling<S>),
    /// A stencil residual installed.
    Stencil(Live<Stencil, S>),
    /// A full residual installed, over the stencil it was promoted from where one is kept.
    Full(Layered<S, F>),
}

/// The depth a decided promotion compiles to. A full promotion from an installed stencil keeps that stencil live
/// under the pending full residual.
pub enum Compiling<S> {
    Stencil(Pending<Stencil>),
    Full(Pending<Full>, Option<Live<Stencil, S>>),
}

/// The cost fact of a function: whether promoting it pays, and the entries after which it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pays {
    /// Not priced yet.
    Unknown,
    /// Does not pay: it pays after `threshold` entries, `u64::MAX` where no entry count repays it (`cost::threshold`).
    No { threshold: u64 },
    /// Pays.
    Yes,
}

/// A residual handed back by a retirement: the stencil or the full one.
pub enum Residual<S, F> {
    Stencil(S),
    Full(F),
}

/// The memo entry of one function.
pub struct MemoEntry<S, F> {
    state: DepthState<S, F>,
    pays: Pays,
}

impl<S, F> MemoEntry<S, F> {
    /// An unpriced entry at depth zero.
    pub const fn start() -> Self {
        Self { state: DepthState::Zero(At::start()), pays: Pays::Unknown }
    }

    /// The function's depth.
    pub fn state(&self) -> &DepthState<S, F> {
        &self.state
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
        Self { pays: Pays::No { threshold: u64::MAX }, ..self }
    }

    /// Gives up the compile the function began (`Compiling`), where its outcome publishes no residual: the function
    /// is at zero facts, or, for a full compile over a kept stencil, at that stencil, which stays installed. Any other
    /// depth is returned as is.
    pub fn abandon(self) -> Self {
        let Self { state, pays } = self;
        let state = match state {
            DepthState::Compiling(Compiling::Stencil(_)) => DepthState::Zero(At::start()),
            DepthState::Compiling(Compiling::Full(_, Some(stencil))) => DepthState::Stencil(stencil),
            DepthState::Compiling(Compiling::Full(_, None)) => DepthState::Zero(At::start()),
            settled => settled,
        };
        Self { state, pays }
    }

    /// The one decision from the function's depth after `runs` entries, under cap `C`, priced as `unit`. A refused
    /// function, or one whose depth is compiling or full, does not move.
    pub fn decide<C: CapLevel>(
        self,
        table: &CostTable,
        prices: &Prices,
        unit: Unit,
        runs: u64,
        cap: Capped<C>,
    ) -> Self {
        if self.is_refused() {
            return self;
        }
        let Self { state, pays } = self;
        let state = match state {
            DepthState::Zero(at) => match at.promote(table, prices, unit, runs, cap) {
                FromZero::Stay(at) => DepthState::Zero(at),
                FromZero::Stencil(pending) => DepthState::Compiling(Compiling::Stencil(pending)),
                FromZero::Full(pending) => DepthState::Compiling(Compiling::Full(pending, None)),
            },
            DepthState::Stencil(live) => match live.promote(table, prices, unit, runs, cap) {
                FromStencil::Stay(live) => DepthState::Stencil(live),
                FromStencil::Full(pending, stencil) => {
                    DepthState::Compiling(Compiling::Full(pending, Some(stencil)))
                }
            },
            settled @ (DepthState::Compiling(_) | DepthState::Full(_)) => settled,
        };
        Self { state, pays }
    }

    /// Installs the stencil residual a `Compiling::Stencil` decision made. Any other depth hands the residual back.
    pub fn install_stencil<C: CapLevel>(self, residual: S, cap: Capped<C>) -> Result<Self, (Self, S)>
    where
        Stencil: Admits<C>,
    {
        let Self { state, pays } = self;
        match state {
            DepthState::Compiling(Compiling::Stencil(pending)) => {
                let state = DepthState::Stencil(install(pending, residual, cap));
                Ok(Self { state, pays })
            }
            state => Err((Self { state, pays }, residual)),
        }
    }

    /// Installs the full residual a `Compiling::Full` decision made, over the stencil it kept. Any other depth hands
    /// the residual back.
    pub fn install_full<C: CapLevel>(self, residual: F, cap: Capped<C>) -> Result<Self, (Self, F)>
    where
        Full: Admits<C>,
    {
        let Self { state, pays } = self;
        match state {
            DepthState::Compiling(Compiling::Full(pending, stencil)) => {
                let state = DepthState::Full(install(pending, residual, cap).over(stencil));
                Ok(Self { state, pays })
            }
            state => Err((Self { state, pays }, residual)),
        }
    }

    /// Retires the installed residual, handing it back. A stencil leaves the function at zero facts; a full residual
    /// leaves it at the stencil it kept, or at zero facts. A function with no residual installed is returned as is.
    pub fn retire(self) -> Result<(Residual<S, F>, Self), Self> {
        let Self { state, pays } = self;
        match state {
            DepthState::Stencil(live) => {
                let (residual, at) = live.retire();
                Ok((Residual::Stencil(residual), Self { state: DepthState::Zero(at), pays }))
            }
            DepthState::Full(layered) => {
                let (residual, retired) = layered.retire();
                let state = match retired {
                    Retired::Stencil(live) => DepthState::Stencil(live),
                    Retired::Zero(at) => DepthState::Zero(at),
                };
                Ok((Residual::Full(residual), Self { state, pays }))
            }
            state => Err(Self { state, pays }),
        }
    }
}
