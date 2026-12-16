//! What is known about one value: its type, representation and lifetime, and why it holds.

use quench_lifetime::lifetime::{self, Lifetime, Regions};
use quench_repr::repr::Repr;

use crate::{Basis, DepId, Deps, Interval, Kind, Kinds, Lattice, Ty};

/// The facts of one value. Fields are read-only: facts are made by the edge that checked them
/// (`proven`), from a checked TypeScript or Wasm type (`declared`), from a constant
/// (`constant`), or as an assumption with its dependency (`observed`), so no rule mints a proof.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Facts {
    ty: Ty,
    repr: Repr,
    life: Lifetime,
    basis: Basis,
}

impl Facts {
    /// Nothing is known: any value, boxed, on the heap. Holds without assumptions.
    pub fn any() -> Self {
        Self {
            ty: Ty::top(),
            repr: Repr::Any,
            life: Lifetime::Heap,
            basis: Basis::Static,
        }
    }

    pub fn constant(ty: Ty) -> Self {
        Self::with(ty, Basis::Static)
    }

    /// The facts `ty`, if `check` holds: the one place a dynamic fact is checked.
    pub fn proven(ty: Ty, check: impl FnOnce() -> bool) -> Option<Self> {
        check().then(|| Self::with(ty, Basis::Edge))
    }

    pub fn declared(ty: Ty) -> Self {
        Self::with(ty, Basis::Declared)
    }

    pub fn observed(ty: Ty, dep: DepId) -> Self {
        Self::with(ty, Basis::Observed(Deps::of(dep)))
    }

    /// Facts read back from the cross-run memo. Opening the memo is the edge that checks them
    /// (the engine and program digests match), so this is a proof like `proven`.
    pub fn restored(ty: Ty, repr: Repr, life: Lifetime, basis: Basis) -> Self {
        Self {
            ty,
            repr,
            life,
            basis,
        }
    }

    fn with(ty: Ty, basis: Basis) -> Self {
        Self {
            repr: representation(&ty),
            ty,
            life: Lifetime::Heap,
            basis,
        }
    }

    /// The same facts with a shorter lifetime, which an escape solve proved.
    pub fn living(self, life: Lifetime) -> Self {
        Self { life, ..self }
    }

    pub fn ty(&self) -> &Ty {
        &self.ty
    }

    pub fn repr(&self) -> Repr {
        self.repr
    }

    pub fn life(&self) -> Lifetime {
        self.life
    }

    pub fn basis(&self) -> &Basis {
        &self.basis
    }

    /// What holds where either may: every part rises, the basis weakens.
    pub fn join(&self, other: &Self, regions: &Regions) -> Self {
        Self {
            ty: self.ty.join(&other.ty),
            repr: self.repr.join(other.repr),
            life: lifetime::join(self.life, other.life, regions),
            basis: self.basis.and(&other.basis),
        }
    }

    /// A value with these facts may stand where `need` is required: every part is at least
    /// as precise (a type within, a representation below, a lifetime no longer).
    pub fn entails(&self, need: &Self, regions: &Regions) -> bool {
        self.ty.leq(&need.ty)
            && self.repr.le(need.repr)
            && lifetime::outlives(need.life, self.life, regions)
    }
}

/// The narrowest representation every value of `ty` fits.
pub fn representation(ty: &Ty) -> Repr {
    let numbers = Kinds::of(Kind::Int).with(Kind::Float);
    if *ty == Ty::bottom() {
        return Repr::Never;
    }
    if ty.kinds.meet(&numbers) == ty.kinds && ty.kinds.contains(Kind::Float) {
        return if ty.int.within(F64_EXACT) {
            Repr::F64
        } else {
            Repr::Any
        };
    }
    match ty.kinds.single() {
        Some(Kind::Int) if ty.int.within(Interval::I32) => Repr::I32,
        Some(Kind::Int) => Repr::I64,
        Some(Kind::Bool) => Repr::Bool,
        Some(Kind::Nil) => Repr::Nil,
        Some(Kind::Str) => Repr::Str,
        Some(Kind::Object) => Repr::Ref,
        Some(Kind::Function) => Repr::Func,
        Some(Kind::Float | Kind::Sym | Kind::BigInt) | None => Repr::Any,
    }
}

/// The integers an `f64` holds exactly.
const F64_EXACT: Interval = Interval {
    lo: -(1 << 53),
    hi: 1 << 53,
};
