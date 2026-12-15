//! A primitive selects its calibrated cost at the operation edge. Sequencing
//! adds costs and a branch takes the larger cost of its two arms.

use super::sem_fold::{Primitive, Summary};
use super::{AllocKind, CallKind};
use quench_rows::Ir;
use quench_rows::cost::{CALIBRATED, CostKind};

impl Primitive {
    /// An exhaustive projection keeps the calibrated table as the only cost vocabulary.
    pub const fn cost_kind(self) -> CostKind {
        match self {
            Self::Alu | Self::Guard | Self::Loop => CostKind::AluOp,
            Self::Load(_) | Self::HeapRead => CostKind::LoadWord,
            Self::Store(_) | Self::HeapWrite => CostKind::StoreWord,
            Self::Call(CallKind::Guest) => CostKind::CallGuest,
            Self::Call(CallKind::Host) => CostKind::CallHost,
            Self::Call(CallKind::Helper) => CostKind::CallHelper,
            Self::Allocate(AllocKind::Record) => CostKind::AllocRecord,
            Self::Allocate(AllocKind::Storage) => CostKind::AllocStorage,
        }
    }

    pub const fn cost(self) -> Ir {
        CALIBRATED.ir(self.cost_kind())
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
    fn unknown() -> Self {
        Ir::MAX
    }
}
