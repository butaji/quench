//! Why a record's row changes, as a type. A quicken (a switch to a more specialized row) takes a
//! `Proved<F>` of the fact `F` the row assumes, and only the proving functions of this module's
//! children (`proof/*.rs`), each of which performs the test that establishes its fact, can make
//! one: a quicken without a proof does not compile. Widening, fusing, retiring and installing a
//! row assume no new fact and need none.

use quench_runtime::vm::rewrite::Rule;

pub(crate) mod calls;
pub(crate) mod derivation;
pub(crate) mod operands;
pub(crate) mod sites;
use std::marker::PhantomData;

/// A fact a quickened row assumes: a marker type, one per distinct fact (never per site).
pub(crate) trait Fact: Copy {}

/// The proof that fact `F` holds at the record being rewritten. Its field is private, so only
/// this module's children construct it, each by the test that proves `F`.
#[derive(Clone, Copy)]
pub(crate) struct Proved<F: Fact>(PhantomData<F>);

impl<F: Fact> Proved<F> {
    /// The proof, made by a proving function of this module's children after its test held.
    #[inline(always)]
    fn holds() -> Self {
        Self(PhantomData)
    }
}

/// Why a record takes a new row: the rewrite rule, where a quicken carries the proof it was
/// given. The only argument `requicken` takes for its rule; `Rule` itself stays the runtime's.
#[derive(Clone, Copy)]
pub(crate) struct Why(Rule);

impl Why {
    /// A fact was refused: the record widens to a more general row.
    pub(crate) const WIDEN: Self = Self(Rule::Widen);
    /// A record and its neighbour take one fused row.
    pub(crate) const FUSE: Self = Self(Rule::Fuse);
    /// A dependency of the row changed: the row goes back to the one that holds without it.
    pub(crate) const RETIRE: Self = Self(Rule::Retire);
    /// A fresh view or body installs its rows.
    pub(crate) const INSTALL: Self = Self(Rule::Install);

    /// The record quickens to the row fact `F` admits, which `proof` shows holds.
    #[inline(always)]
    pub(crate) fn quicken<F: Fact>(_proof: Proved<F>) -> Self {
        Self(Rule::Quicken)
    }

    /// The runtime's rule this rewrite is.
    #[inline(always)]
    pub(crate) fn rule(self) -> Rule {
        self.0
    }
}
