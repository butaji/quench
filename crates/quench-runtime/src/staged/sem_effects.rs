//! The effects summary of `Stage`: the `Effects` a row may do, primitive by primitive, as the effect rows declare
//! them (`effects::{reads, writes}`, `HEAP_READ`, `HEAP_WRITE`). `effects_of` runs a row over `EffectsStage` and
//! reads the union it leaves.

use super::effects::{HEAP_READ, HEAP_WRITE, Effects, reads, writes};
use super::sem_fold::{Primitive, Summarized, Summary};
use super::{AllocKind, CallKind};
use quench_rows::Lattice;

/// The effect summary of a row: the union of what its primitives may do.
pub type EffectsStage = Summarized<Effects>;

impl Summary for Effects {
    fn of(primitive: Primitive) -> Self {
        primitive.effects()
    }
    fn then(self, next: Self) -> Self {
        self.union(next)
    }
    fn either(self, other: Self) -> Self {
        self.union(other)
    }
    fn unknown() -> Self {
        <Effects as Lattice>::TOP
    }
}

impl Primitive {
    /// What the primitive may do, as its effect row declares it.
    pub const fn effects(self) -> Effects {
        match self {
            Self::Alu => Effects::PURE,
            Self::Load(region) => reads(region),
            Self::Store(region) => writes(region),
            Self::HeapRead => HEAP_READ,
            Self::HeapWrite => HEAP_WRITE,
            Self::Guard => Effects::MAY_EXIT,
            Self::Loop => Effects::CONTROL,
            Self::Call(kind) => call_of(kind),
            Self::Allocate(kind) => allocate_of(kind),
        }
    }
}

/// A call leaves the straight line and may throw and touch the heap; guest code and host functions may run more
/// guest code, a runtime helper does not.
const fn call_of(kind: CallKind) -> Effects {
    let helper = Effects::CONTROL.union(Effects::MAY_THROW).union(HEAP_READ).union(HEAP_WRITE);
    match kind {
        CallKind::Guest | CallKind::Host => helper.union(Effects::CALLS_JS),
        CallKind::Helper => helper,
    }
}

/// An allocation makes a record or storage, and a collection may come due.
const fn allocate_of(kind: AllocKind) -> Effects {
    match kind {
        AllocKind::Record | AllocKind::Storage => Effects::ALLOCATES.union(Effects::MAY_COLLECT),
    }
}

/// The effects of a row: `row` runs over an `EffectsStage`, and the summary it leaves.
pub fn effects_of(row: impl FnOnce(&mut EffectsStage)) -> Effects {
    let mut stage = EffectsStage::default();
    row(&mut stage);
    stage.summary()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staged::Stage;
    use crate::staged::region::Region;

    #[test]
    fn a_load_and_a_store_name_their_regions() {
        let effects = effects_of(|stage| {
            stage.load_u32(Region::Frame.mutable(), (), 0);
            stage.store_u32(Region::ObjectSlots.mutable(), (), 0, ());
        });
        assert_eq!(effects, reads(Region::Frame).union(writes(Region::ObjectSlots)));
    }

    #[test]
    fn a_guest_call_may_run_guest_code() {
        assert!(effects_of(|stage| stage.call(CallKind::Guest)).contains(Effects::CALLS_JS));
        assert!(!effects_of(|stage| stage.call(CallKind::Helper)).contains(Effects::CALLS_JS));
    }

    #[test]
    fn an_opcode_names_its_effects_by_its_row() {
        use crate::bytecode::Op;
        use crate::staged::op_summary::effects_of_op;
        assert!(effects_of_op(Op::GetField).contains(HEAP_READ));
        assert!(effects_of_op(Op::Call).contains(Effects::CALLS_JS));
        assert_eq!(effects_of_op(Op::WasmI32Add), Effects::PURE);
    }
}
