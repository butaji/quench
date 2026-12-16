//! Why a record's row changes, as a type. A quicken (a switch to a more specialized row) takes a `Proven<F>` of the
//! fact `F` the row assumes. Every proof is a `quench_edge::Proven`, made by an edge prover, so a quicken without a
//! proof does not compile. Widening, fusing, retiring and installing a row assume no new fact and need none.

pub(crate) mod calls;
pub(crate) mod derivation;
pub(crate) mod operands;
pub(crate) mod sites;

pub(crate) use quench_edge::Proven;

/// The rewrite rule a `Why` names. Each maps to the runtime's `RuleSite` of the same name
/// (`quench_runtime::vm::rewrite`); every one assumes no fact beyond the proof it was given.
#[derive(Clone, Copy)]
pub(crate) enum Rule {
    Quicken,
    Widen,
    Fuse,
    Retire,
    Install,
}

/// Why a record takes a new row: the rewrite rule, where a quicken carries the proof it was
/// given. The only argument `requicken` takes for its rule.
#[derive(Clone, Copy)]
pub(crate) struct Why(Rule);

impl Why {
    /// A fact was refused: the record widens to a more general row.
    pub(crate) const WIDEN: Self = Self(Rule::Widen);
    /// A record and its neighbour take one fused row.
    pub(crate) const FUSE: Self = Self(Rule::Fuse);
    /// A dependency of the row changed: the row goes back to the one that holds without it.
    pub(crate) const RETIRE: Self = Self(Rule::Retire);
    /// A fresh view or body installs its rows, or a row's own action (a link, a hint) is taken.
    pub(crate) const INSTALL: Self = Self(Rule::Install);

    /// The record quickens to the row fact `F` admits, which `proof` shows holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn quicken<F: quench_edge::Fact>(_proof: Proven<F>) -> Self {
        Self(Rule::Quicken)
    }

    /// The runtime's rule this rewrite is.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn rule(self) -> Rule {
        self.0
    }
}
