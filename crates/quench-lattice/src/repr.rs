//! Representation facts. The lattice value is the machine's own `Slot` (one home for the
//! vocabulary): a slot is admissible for a type when every value the type allows fits it, and
//! the fact is flat (`Exact::Any` = the uniform tagged word).

use quench_machine::Slot;

use crate::{Exact, Interval, Kind, Kinds, Lattice, Ty};

/// Every value of `ty` fits `slot`. `F32` is never derived from a type: only a declaration
/// (a Wasm `f32`) states it.
pub fn admits(slot: Slot, ty: &Ty) -> bool {
    let only = |kinds: Kinds| ty.kinds.meet(&kinds) == ty.kinds;
    match slot {
        Slot::Tagged => true,
        Slot::I32 => only(Kinds::of(Kind::Int)) && ty.int.within(Interval::I32),
        Slot::I64 => only(Kinds::of(Kind::Int)),
        Slot::F64 => only(Kinds::of(Kind::Int).with(Kind::Float)) && ty.int.within(F64_EXACT),
        Slot::F32 => false,
        Slot::Bit => only(Kinds::of(Kind::Bool)),
        Slot::Address => only(Kinds::of(Kind::Object).with(Kind::Function)),
    }
}

/// The narrowest slot `ty` admits, as a lattice fact.
pub fn representation(ty: &Ty) -> Exact<Slot> {
    if *ty == Ty::bottom() {
        return Exact::None;
    }
    let narrowest = [Slot::Bit, Slot::I32, Slot::I64, Slot::F64, Slot::Address];
    Exact::Is(
        narrowest
            .into_iter()
            .find(|slot| admits(*slot, ty))
            .unwrap_or(Slot::Tagged),
    )
}

/// The integers an `f64` holds exactly.
const F64_EXACT: Interval = Interval {
    lo: -(1 << 53),
    hi: 1 << 53,
};
