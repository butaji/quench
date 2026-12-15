//! What an operation reads, writes and may do, as data (Stage v2): the alias regions a native
//! load or store belongs to, and one effect type, `Effects`, which every opcode row declares
//! (`bytecode::opcode_rows`) and every `Operation` has. A specializer reads them to keep facts
//! across operations (a fact about a region survives until an operation that writes the region);
//! the bytecode rewrites read whether an instruction writes the heap, throws or leaves its line.

pub use super::region::Region;
use super::{Allocation, CallOperation, Operation};
use quench_rows::effects::CallEffects;

/// A set of regions, one bit each, so a fact's invalidation is a mask intersection.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RegionSet(pub(crate) u16);

impl RegionSet {
    pub(crate) const NONE: Self = Self(0);

    pub(crate) const fn of(region: Region) -> Self {
        Self(1 << region as u16)
    }

    pub(crate) const fn with(self, region: Region) -> Self {
        Self(self.0 | 1 << region as u16)
    }

    pub(crate) const fn contains(self, region: Region) -> bool {
        self.0 & 1 << region as u16 != 0
    }

    /// Every region but the frame: the memory an opcode row's heap read or write names.
    const HEAP: Self = Self(!Self::of(Region::Frame).0);

    const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    const fn includes(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// The regions whose writes change an object's shape, form or prototype link, or the storage they point into: the
    /// layout word, the payload and records words, and array elements (their storage form).
    const SHAPE: Self = Self::of(Region::ShapeWord)
        .with(Region::Payload)
        .with(Region::Records)
        .with(Region::Elements);

    /// The regions whose writes change a property or environment slot's value in place: object slots, captured cells,
    /// and array elements.
    const SLOTS: Self = Self::of(Region::ObjectSlots)
        .with(Region::Cells)
        .with(Region::Elements);
}

/// An operation's effect row. `may_collect` is separate from `may_alloc`: an allocation whose
/// fast path is inline does not collect; only a slow helper and a safepoint do. `control` is a
/// transfer of control the instruction makes (a jump, a return, a throw), which the bytecode
/// rewrites never move an instruction across.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Effects {
    pub(crate) reads: RegionSet,
    pub(crate) writes: RegionSet,
    pub(crate) may_alloc: bool,
    pub(crate) may_collect: bool,
    pub(crate) may_call_js: bool,
    pub(crate) may_throw: bool,
    pub(crate) control: bool,
}

impl Effects {
    pub(crate) const NONE: Self = Self {
        reads: RegionSet::NONE,
        writes: RegionSet::NONE,
        may_alloc: false,
        may_collect: false,
        may_call_js: false,
        may_throw: false,
        control: false,
    };

    /// An opcode row that reads the heap.
    pub(crate) const HEAP_READ: Self = Self {
        reads: RegionSet::HEAP,
        ..Self::NONE
    };

    /// An opcode row that writes the heap.
    pub(crate) const HEAP_WRITE: Self = Self {
        writes: RegionSet::HEAP,
        ..Self::NONE
    };

    /// An opcode row whose step may allocate a heap value or call guest code, so it may make a
    /// collection due (`note_allocation`). Conservative: every row has it unless its step only moves
    /// registers, jumps or reads and writes a frame local, or is a Wasm op that is pure or control
    /// alone.
    pub(crate) const MAY_ALLOC: Self = Self {
        may_alloc: true,
        ..Self::NONE
    };

    /// A step that may run guest code: a call, a getter, setter, proxy trap or conversion method, a
    /// resumption.
    pub(crate) const CALLS_JS: Self = Self {
        may_call_js: true,
        ..Self::NONE
    };

    /// A transfer of control: a jump, a return, a throw.
    pub(crate) const CONTROL: Self = Self {
        control: true,
        ..Self::NONE
    };

    /// Everything either row may do.
    pub(crate) const fn union(self, other: Self) -> Self {
        Self {
            reads: self.reads.union(other.reads),
            writes: self.writes.union(other.writes),
            may_alloc: self.may_alloc | other.may_alloc,
            may_collect: self.may_collect | other.may_collect,
            may_call_js: self.may_call_js | other.may_call_js,
            may_throw: self.may_throw | other.may_throw,
            control: self.control | other.control,
        }
    }

    /// Whether this row allows everything `other` may do.
    pub(crate) const fn includes(self, other: Self) -> bool {
        self.reads.includes(other.reads)
            && self.writes.includes(other.writes)
            && (self.may_alloc | !other.may_alloc)
            && (self.may_collect | !other.may_collect)
            && (self.may_call_js | !other.may_call_js)
            && (self.may_throw | !other.may_throw)
            && (self.control | !other.control)
    }

    /// Whether the row may write memory other than the frame.
    pub(crate) const fn writes_heap(self) -> bool {
        self.writes.0 & RegionSet::HEAP.0 != 0
    }

    /// What a call of a body whose rows sum to this effect may do to a caller's proofs (`CallEffects`): guest code it may
    /// run is unknown, else the regions its writes reach decide.
    pub(crate) const fn call_effects(self) -> CallEffects {
        if self.may_call_js {
            return CallEffects::UNKNOWN;
        }
        CallEffects {
            reshapes: self.writes.intersects(RegionSet::SHAPE),
            writes_slots: self.writes.intersects(RegionSet::SLOTS),
        }
    }

    pub(super) const fn reads(region: Region) -> Self {
        Self {
            reads: RegionSet::of(region),
            ..Self::NONE
        }
    }

    pub(super) const fn writes(region: Region) -> Self {
        Self {
            writes: RegionSet::of(region),
            ..Self::NONE
        }
    }

    /// A check that may throw and touches nothing.
    pub(crate) const THROWS: Self = Self {
        may_throw: true,
        ..Self::NONE
    };

    /// A safepoint: a due collection runs there.
    pub(super) const COLLECTS: Self = Self {
        may_collect: true,
        ..Self::NONE
    };

    /// An element read: the elements, and a getter or proxy trap its host arm may run.
    pub(super) const ELEMENT_READ: Self = Self {
        reads: RegionSet::of(Region::Elements),
        may_call_js: true,
        may_throw: true,
        ..Self::NONE
    };

    /// A planned field read: the slots, shape, records and payload, and a getter it may run.
    pub(super) const FIELD_READ: Self = Self {
        reads: RegionSet::of(Region::ObjectSlots)
            .with(Region::ShapeWord)
            .with(Region::Records)
            .with(Region::Payload),
        may_call_js: true,
        may_throw: true,
        ..Self::NONE
    };

    /// An operation that may run guest code or collect: it reads and writes every region, and may
    /// leave its line.
    pub(super) const ANY: Self = Self {
        reads: RegionSet(!0),
        writes: RegionSet(!0),
        may_alloc: true,
        may_collect: true,
        may_call_js: true,
        may_throw: true,
        control: true,
    };
}

impl<W> CallOperation<W> {
    /// The effect row of a call-protocol step: the guards leave and write nothing, the window
    /// writes the callee's registers, and a site names a call, which may run anything.
    const fn effects(&self) -> Effects {
        match self {
            Self::Callee { .. }
            | Self::Receiver { .. }
            | Self::BindThis { .. }
            | Self::Room { .. }
            | Self::Complete { .. } => Effects::NONE,
            Self::Window { .. } => Effects::writes(Region::Frame),
            Self::Site(_) => Effects::ANY,
        }
    }
}

impl<W, P> Operation<W, P> {
    /// Whether the operation may move an array's backing or the record table: it adds or removes
    /// elements (writes `Region::Elements`), allocates (a new record block) or may run guest code,
    /// which can do either. Native code leaves before a collection. An element read's host arm
    /// answers by a pure lookup or leaves where the VM would run a getter, so a read does not.
    pub fn moves_arrays(&self) -> bool {
        let effects = self.effects();
        !matches!(self, Self::ElementRead { .. })
            && (effects.writes.contains(Region::Elements)
                || effects.may_alloc
                || effects.may_call_js)
    }

}

/// The effect-row table of `Operation`: one arm per variant and no wildcard, expanded into
/// `Operation::effects`, so an operation without a row does not compile. An arm whose row is
/// `Effects::ANY` is one no specializer keeps facts across yet: it may run guest code, collect,
/// or touch regions its row does not name.
macro_rules! effect_table {
    ($($(#[$cfg:meta])* $row:pat => $effects:expr,)+) => {
        impl<W, P> Operation<W, P> {
            /// The effect row of the operation, from its variant alone.
            pub(crate) const fn effects(&self) -> Effects {
                match self {
                    $($(#[$cfg])* $row => $effects,)+
                }
            }
        }
    };
}

effect_table! {
    Self::Move { .. } | Self::LoadConst { .. } | Self::LoadThis { .. } => Effects::NONE,
    Self::Jump { .. } | Self::JumpIf { .. } | Self::Return { .. } => Effects::CONTROL,
    Self::Number { .. } | Self::LogicalNot { .. } | Self::Nop { .. } => Effects::NONE,
    Self::LoadLocalPlain { .. } | Self::LoadLocalChecked { .. } => Effects::reads(Region::Frame),
    Self::StoreLocalPlain { .. } | Self::StoreLocalChecked { .. } => Effects::writes(Region::Frame),
    Self::InitializeLocal { .. } => Effects::writes(Region::Frame),
    Self::CompareJump { comparison, .. } => {
        if comparison.runs_guest_code() { Effects::ANY } else { Effects::CONTROL }
    },
    // A counted loop reads and writes its window and may leave to the VM, which raises Lua's errors.
    Self::CountedLoop { .. } => Effects::ANY,
    Self::RequireObjectCoercible { .. } | Self::RequireIteratorResult { .. } => Effects::THROWS,
    Self::Safepoint { .. } => Effects::COLLECTS,
    Self::Call(operation) => operation.effects(),
    Self::IndexWrite { .. } | Self::DefineElement { .. } => Effects::writes(Region::Elements),
    Self::ElementRead { .. } => Effects::ELEMENT_READ,
    Self::Allocate { allocation, .. } => allocation_effects(allocation),
    Self::GetField { .. } => Effects::FIELD_READ,
    // A suspension resumes the activation after anything: an `await` may run guest code
    // through PromiseResolve, and the frame's state is the generator's again.
    #[cfg(not(stencil_build))]
    Self::Suspend { .. } => Effects::ANY,
    Self::ElementWrite { .. } | Self::SetField { .. } | Self::StoreField { .. } => Effects::ANY,
    Self::FieldAdd { .. } | Self::Delete { .. } | Self::FieldGetHost { .. } => Effects::ANY,
    Self::IndexGetHost { .. } | Self::FieldStoreMiss { .. } => Effects::ANY,
    Self::LoadCallee { .. } | Self::TypeofIndex { .. } | Self::TypeofTest { .. } => Effects::ANY,
    Self::TypeofString { .. } | Self::AddSite { .. } | Self::NamingSite { .. } => Effects::ANY,
    Self::InstanceOf { .. } | Self::DirectArray { .. } | Self::ArrayLength { .. } => Effects::ANY,
    Self::TypedLength { .. } | Self::ArrayAppend { .. } => Effects::ANY,
    #[cfg(not(stencil_build))]
    Self::SuperConstArrayObject2 { .. } => Effects::ANY,
    Self::GuardIdentity { .. } | Self::GuardLive { .. } | Self::GuardRealm { .. } => Effects::ANY,
    Self::GuardDeclared { .. } | Self::GuardPrototype { .. } | Self::GuardShape { .. } => {
        Effects::ANY
    },
    Self::GuardStores { .. } | Self::BackEdge { .. } | Self::IndexSetHelper { .. } => Effects::ANY,
    Self::LoadName { .. } | Self::Void { .. } | Self::Unary { .. } => Effects::ANY,
    Self::PropertyKey { .. } | Self::Equality { .. } | Self::Binary { .. } => Effects::ANY,
    Self::LoadEnvLocal { .. } | Self::StoreEnvLocal { .. } => Effects::ANY,
    Self::ArgumentsLength { .. } | Self::ArgumentGet { .. } | Self::CloneEnv { .. } => Effects::ANY,
    Self::GlobalTypeof { .. } | Self::SetFunctionName { .. } | Self::GlobalWrite { .. } => {
        Effects::ANY
    },
    Self::GlobalLexicalLoad { .. } | Self::GlobalLexicalStore { .. } => Effects::ANY,
    Self::Protocol { .. } | Self::ForInNext { .. } | Self::EnumeratedGet { .. } => Effects::ANY,
    Self::IteratorCleanupPush { .. } | Self::IteratorCleanupPop { .. } => Effects::ANY,
    Self::StringCaseIndex { .. } | Self::SpreadCall { .. } | Self::SuperCall { .. } => Effects::ANY,
    Self::Throw { .. } | Self::ElementReadOperand { .. } | Self::IncDecLocal { .. } => Effects::ANY,
    Self::LoadCapture { .. } | Self::StoreCapture { .. } => Effects::ANY,
    #[cfg(not(stencil_build))]
    Self::WasmFloat { .. } | Self::WasmInt { .. } | Self::WasmJump { .. } => Effects::ANY,
    #[cfg(not(stencil_build))]
    Self::BranchTable { .. } | Self::WasmState { .. } | Self::WasmAccess { .. } => Effects::ANY,
    #[cfg(not(stencil_build))]
    Self::WasmVector { .. } => Effects::ANY,
    Self::Prologue { .. } | Self::BodyEntry { .. } => Effects::ANY,
}

/// The effect row of an allocation: a fresh record's writes, widened by what the allocation reads
/// or promotes.
const fn allocation_effects(allocation: &Allocation) -> Effects {
    match allocation {
        // A closure promotes the activation's captured locals into its environment.
        Allocation::Closure { .. } => {
            let fresh = fresh_record_effects();
            Effects {
                writes: fresh.writes.with(Region::Frame),
                ..fresh
            }
        }
        // A callee-argument regexp literal reads its callee register, and its shared object's
        // `lastIndex` and the proofs it is kept under (`Vm::regexp_literal_argument_of`).
        Allocation::RegExp {
            callee: Some(_), ..
        } => Effects {
            reads: RegionSet::of(Region::Frame)
                .with(Region::ObjectSlots)
                .with(Region::ShapeWord)
                .with(Region::Records),
            ..fresh_record_effects()
        },
        Allocation::Empty
        | Allocation::Array { .. }
        | Allocation::RegExp { callee: None, .. }
        | Allocation::ConstArray { .. } => fresh_record_effects(),
        Allocation::ObjectLiteral { .. }
        | Allocation::ObjectPair { .. }
        | Allocation::ArrayOf { .. }
        | Allocation::Template { .. } => Effects {
            reads: RegionSet::of(Region::Frame),
            ..fresh_record_effects()
        },
        Allocation::Concat { .. } => Effects::ANY,
    }
}

/// The effect row of a fresh record: it allocates and writes the heap's record metadata and the
/// record's own words.
const fn fresh_record_effects() -> Effects {
    Effects {
        writes: RegionSet::of(Region::HeapMeta)
            .with(Region::ObjectSlots)
            .with(Region::Records)
            .with(Region::ShapeWord)
            .with(Region::Payload),
        may_alloc: true,
        ..Effects::NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::Operand;

    type Row = Operation<u64, ()>;

    #[test]
    fn only_operations_that_store_allocate_or_run_guest_code_move_arrays() {
        assert!(stay_rows().iter().all(|row| !row.moves_arrays()));
        let move_arrays: [Row; 4] = [
            Operation::ElementWrite {
                value: 0,
                base: 1,
                key: 2,
                strict: false,
            },
            Operation::IndexWrite {
                index: 0,
                value: 0,
                proof: (),
            },
            Operation::Allocate {
                destination: 0,
                allocation: Allocation::Empty,
                proof: (),
            },
            Operation::Binary {
                destination: 0,
                left: crate::bytecode::Operand::register(1),
                right: crate::bytecode::Operand::register(2),
                operator: 0,
            },
        ];
        assert!(move_arrays.iter().all(Row::moves_arrays));
    }

    fn stay_rows() -> [Row; 5] {
        [
            Operation::ElementRead {
                base: 0,
                key: Operand(1),
                destination: 0,
            },
            Operation::Move {
                destination: 0,
                source: 1,
            },
            Operation::Jump,
            Operation::Safepoint { proof: () },
            Operation::LoadThis { destination: 0 },
        ]
    }
}
