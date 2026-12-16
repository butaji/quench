//! A fact: a lattice value with its basis.

use crate::{Basis, DepId, Deps, Lattice};

/// A lattice value and why it holds. Fields are private: a fact is made only by the edge that
/// checked it (`proven`), from a checked TypeScript type (`declared`), from a constant (`static`),
/// or as an assumption with its dependency (`observed`), so no core code can mint a proof.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Fact<L> {
    value: L,
    basis: Basis,
}

impl<L: Lattice> Fact<L> {
    pub fn constant(value: L) -> Self {
        Self {
            value,
            basis: Basis::Static,
        }
    }

    /// The fact `value`, if `check` holds: the one place a dynamic fact is checked.
    pub fn proven(value: L, check: impl FnOnce() -> bool) -> Option<Self> {
        check().then_some(Self {
            value,
            basis: Basis::Edge,
        })
    }

    pub fn declared(value: L) -> Self {
        Self {
            value,
            basis: Basis::Declared,
        }
    }

    pub fn observed(value: L, dep: DepId) -> Self {
        Self {
            value,
            basis: Basis::Observed(Deps::of(dep)),
        }
    }

    pub fn value(&self) -> &L {
        &self.value
    }

    pub fn basis(&self) -> &Basis {
        &self.basis
    }

    /// What holds where either fact may: the values join, the bases weaken.
    pub fn join(&self, other: &Self) -> Self {
        Self {
            value: self.value.join(&other.value),
            basis: self.basis.and(&other.basis),
        }
    }

    /// What holds where both facts do: the values meet, and the result needs both bases.
    pub fn meet(&self, other: &Self) -> Self {
        Self {
            value: self.value.meet(&other.value),
            basis: self.basis.and(&other.basis),
        }
    }

    /// The fact with a value derived from this one (a transfer function), keeping its basis.
    pub fn map<M: Lattice>(&self, derive: impl FnOnce(&L) -> M) -> Fact<M> {
        Fact {
            value: derive(&self.value),
            basis: self.basis.clone(),
        }
    }
}
