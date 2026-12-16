//! Everything the core knows about one value: its type fact (`quench-lattice`), its
//! representation (`quench-repr`) and its lifetime (`quench-lifetime`), and their one
//! projection to the machine's `Slot` and `Place`.

use quench_lattice::{Deps, Fact, Interval, Kind, Kinds, Lattice, Ty};
use quench_lifetime::lifetime::{self, Lifetime, Regions};
use quench_machine::{Place, Slot};
use quench_repr::repr::Repr;

/// The type, representation and lifetime of one value. The representation and lifetime are
/// chosen from the type and an escape solve, and retire with the type facts they came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Facts {
    pub ty: Fact<Ty>,
    pub repr: Repr,
    pub life: Lifetime,
}

impl Facts {
    /// A value of `ty`: its narrowest representation, on the heap until an escape solve proves
    /// a shorter lifetime.
    pub fn of(ty: Fact<Ty>) -> Self {
        let repr = representation(ty.value());
        Self {
            ty,
            repr,
            life: Lifetime::Heap,
        }
    }

    pub fn join(&self, other: &Self, regions: &Regions) -> Self {
        Self {
            ty: self.ty.join(&other.ty),
            repr: self.repr.join(other.repr),
            life: lifetime::join(self.life, other.life, regions),
        }
    }

    /// The dependencies a residual specialized to these facts subscribes to.
    pub fn deps(&self) -> Option<&Deps> {
        self.ty.basis().deps()
    }

    /// How a residual holds the value.
    pub const fn slot(&self) -> Slot {
        match self.repr {
            Repr::I32 => Slot::I32,
            Repr::I64 => Slot::I64,
            Repr::F64 => Slot::F64,
            Repr::Bool => Slot::Bit,
            Repr::Str | Repr::Ref | Repr::Func => Slot::Address,
            Repr::Never | Repr::Nil | Repr::Any => Slot::Tagged,
        }
    }

    /// Where a residual allocates the value.
    pub const fn place(&self) -> Place {
        match self.life {
            Lifetime::Register => Place::Register,
            Lifetime::Region(_) => Place::Region,
            Lifetime::Static => Place::Static,
            Lifetime::Heap => Place::Heap,
        }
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
