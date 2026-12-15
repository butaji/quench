//! The cost summary of `Stage`: the Ir a row runs, primitive by primitive. Each primitive charges the calibrated row
//! of its class (`PRIMITIVE_COST`, read from `quench_rows::CALIBRATED`). A condition costs its worse arm (`max`), as
//! the row runs one arm; the statements around it add.

use super::sem_fold::{Primitive, Summarized, Summary};
use super::{AllocKind, CallKind};
use quench_rows::Ir;
use quench_rows::cost::{CALIBRATED, CostKind};

/// The cost summary of a row: the Ir its primitives charge.
pub type CostStage = Summarized<Ir>;

/// The cost class of a primitive: the key of `PRIMITIVE_COST`. Classes that share a row (a load and a heap read)
/// are one class each, so each primitive names its class and the table alone names the kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Alu,
    Load,
    Store,
    HeapRead,
    HeapWrite,
    Guard,
    Loop,
    CallGuest,
    CallHost,
    CallHelper,
    AllocRecord,
    AllocStorage,
}

/// Each class's cost kind: one row per class, read from `CALIBRATED`.
const PRIMITIVE_COST: [(Class, CostKind); 12] = [
    (Class::Alu, CostKind::AluOp),
    (Class::Load, CostKind::LoadWord),
    (Class::Store, CostKind::StoreWord),
    (Class::HeapRead, CostKind::LoadWord),
    (Class::HeapWrite, CostKind::StoreWord),
    (Class::Guard, CostKind::AluOp),
    (Class::Loop, CostKind::AluOp),
    (Class::CallGuest, CostKind::CallGuest),
    (Class::CallHost, CostKind::CallHost),
    (Class::CallHelper, CostKind::CallHelper),
    (Class::AllocRecord, CostKind::AllocRecord),
    (Class::AllocStorage, CostKind::AllocStorage),
];

impl Primitive {
    /// The class that prices the primitive.
    pub const fn class(self) -> Class {
        match self {
            Self::Alu => Class::Alu,
            Self::Load(_) => Class::Load,
            Self::Store(_) => Class::Store,
            Self::HeapRead => Class::HeapRead,
            Self::HeapWrite => Class::HeapWrite,
            Self::Guard => Class::Guard,
            Self::Loop => Class::Loop,
            Self::Call(kind) => call_class(kind),
            Self::Allocate(kind) => allocate_class(kind),
        }
    }
}

/// A guest call and a host call each cross into their own body or function; a helper runs no guest code.
const fn call_class(kind: CallKind) -> Class {
    match kind {
        CallKind::Guest => Class::CallGuest,
        CallKind::Host => Class::CallHost,
        CallKind::Helper => Class::CallHelper,
    }
}

const fn allocate_class(kind: AllocKind) -> Class {
    match kind {
        AllocKind::Record => Class::AllocRecord,
        AllocKind::Storage => Class::AllocStorage,
    }
}

impl Primitive {
    /// The Ir one execution of the primitive charges, from its class's calibrated row.
    pub fn cost(self) -> Ir {
        let class = self.class();
        let kind = PRIMITIVE_COST
            .iter()
            .find(|row| row.0 == class)
            .map(|row| row.1)
            .expect("every class has a cost row (`primitive_cost_covers_every_class`)");
        CALIBRATED.ir(kind)
    }
}

impl Summary for Ir {
    fn of(primitive: Primitive) -> Self {
        primitive.cost()
    }
    fn then(self, next: Self) -> Self {
        self + next
    }
    fn either(self, other: Self) -> Self {
        self.max(other)
    }
}

/// The cost of a row: `row` runs over a `CostStage`, and the summary it leaves.
pub fn cost_of(row: impl FnOnce(&mut CostStage)) -> Ir {
    let mut stage = CostStage::default();
    row(&mut stage);
    stage.summary()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_cost_covers_every_class() {
        let classes = [
            Class::Alu,
            Class::Load,
            Class::Store,
            Class::HeapRead,
            Class::HeapWrite,
            Class::Guard,
            Class::Loop,
            Class::CallGuest,
            Class::CallHost,
            Class::CallHelper,
            Class::AllocRecord,
            Class::AllocStorage,
        ];
        assert!(classes.iter().all(|class| PRIMITIVE_COST.iter().any(|row| row.0 == *class)));
        assert_eq!(PRIMITIVE_COST.len(), classes.len());
    }
}
