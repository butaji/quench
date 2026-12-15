//! What an operation reads, writes and may do, as data (Stage v2): the memory regions a native load or store belongs
//! to, and the one effect type, `quench_rows::Effects`, which every opcode row declares (`bytecode::opcode_rows`) and
//! every `Operation` has. A specializer reads them to keep facts across operations (a fact about a region survives
//! until an operation that writes the region); the bytecode rewrites read whether an instruction writes the heap,
//! throws or leaves its line.

pub use super::region::Region;
use super::{Allocation, CallOperation, Operation};
pub use quench_rows::Effects;
use quench_rows::Lattice;
use quench_rows::effects::CallEffects;

/// The mask of a region: its bit in a region set.
const fn bit(region: Region) -> u16 {
    1 << region as u16
}

/// Every region but the frame: the memory an opcode row's heap read or write names.
const HEAP_MASK: u16 = !bit(Region::Frame);

/// The regions whose writes change an object's shape, form or prototype link, or the storage they point into: the
/// layout word, the payload and records words, and array elements (their storage form).
const SHAPE_MASK: u16 = bit(Region::ShapeWord) | bit(Region::Payload) | bit(Region::Records) | bit(Region::Elements);

/// The regions whose writes change a property or environment slot's value in place: object slots, captured cells,
/// and array elements.
const SLOT_MASK: u16 = bit(Region::ObjectSlots) | bit(Region::Cells) | bit(Region::Elements);

/// An opcode row that reads the heap.
pub(crate) const HEAP_READ: Effects = Effects::READS_HEAP.union(Effects::reads_regions(HEAP_MASK));

/// An opcode row that writes the heap.
pub(crate) const HEAP_WRITE: Effects = Effects::WRITES_HEAP.union(Effects::writes_regions(HEAP_MASK));

/// Reads `region`: a read of any region but the frame is a heap read.
pub(super) const fn reads(region: Region) -> Effects {
    Effects::reads_region(region as u32).union(heap_flag(region, Effects::READS_HEAP))
}

/// Writes `region`: a write of any region but the frame is a heap write.
pub(super) const fn writes(region: Region) -> Effects {
    Effects::writes_region(region as u32).union(heap_flag(region, Effects::WRITES_HEAP))
}

const fn heap_flag(region: Region, flag: Effects) -> Effects {
    match region {
        Region::Frame => Effects::PURE,
        _ => flag,
    }
}

/// Everything an operation may do: every region read and written, and every flag.
const ANY: Effects = Effects::TOP;

/// An element read: the elements, and a getter or proxy trap its host arm may run.
const ELEMENT_READ: Effects = reads(Region::Elements)
    .union(Effects::CALLS_JS)
    .union(Effects::MAY_THROW);

/// A planned field read: the slots, shape, records and payload, and a getter it may run.
const FIELD_READ: Effects = reads(Region::ObjectSlots)
    .union(reads(Region::ShapeWord))
    .union(reads(Region::Records))
    .union(reads(Region::Payload))
    .union(Effects::CALLS_JS)
    .union(Effects::MAY_THROW);

/// What a call of a body whose rows sum to `effects` may do to a caller's proofs (`CallEffects`): guest code it may
/// run is unknown, else the regions its writes reach decide.
pub(crate) const fn call_effects(effects: Effects) -> CallEffects {
    if effects.contains(Effects::CALLS_JS) {
        return CallEffects::UNKNOWN;
    }
    let written = effects.written_regions();
    CallEffects {
        reshapes: written & SHAPE_MASK != 0,
        writes_slots: written & SLOT_MASK != 0,
    }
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
            | Self::Complete { .. } => Effects::PURE,
            Self::Window { .. } => writes(Region::Frame),
            Self::Site(_) => ANY,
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
            && (effects.written_regions() & bit(Region::Elements) != 0
                || effects.contains(Effects::ALLOCATES)
                || effects.contains(Effects::CALLS_JS))
    }

}

/// The effect-row table of `Operation`: one arm per variant and no wildcard, expanded into
/// `Operation::effects`, so an operation without a row does not compile. An arm whose row is
/// `ANY` is one no specializer keeps facts across yet: it may run guest code, collect,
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
    Self::Move { .. } | Self::LoadConst { .. } | Self::LoadThis { .. } => Effects::PURE,
    Self::Jump { .. } | Self::JumpIf { .. } | Self::Return { .. } => Effects::CONTROL,
    Self::Number { .. } | Self::LogicalNot { .. } | Self::Nop { .. } => Effects::PURE,
    Self::LoadLocalPlain { .. } | Self::LoadLocalChecked { .. } => reads(Region::Frame),
    Self::StoreLocalPlain { .. } | Self::StoreLocalChecked { .. } => writes(Region::Frame),
    Self::InitializeLocal { .. } => writes(Region::Frame),
    Self::CompareJump { comparison, .. } => {
        if comparison.runs_guest_code() { ANY } else { Effects::CONTROL }
    },
    Self::RequireObjectCoercible { .. } | Self::RequireIteratorResult { .. } => Effects::MAY_THROW,
    Self::Safepoint { .. } => Effects::MAY_COLLECT,
    Self::Call(operation) => operation.effects(),
    Self::IndexWrite { .. } | Self::DefineElement { .. } => writes(Region::Elements),
    Self::ElementRead { .. } => ELEMENT_READ,
    Self::Allocate { allocation, .. } => allocation_effects(allocation),
    Self::GetField { .. } => FIELD_READ,
    // A suspension resumes the activation after anything: an `await` may run guest code
    // through PromiseResolve, and the frame's state is the generator's again.
    #[cfg(not(stencil_build))]
    Self::Suspend { .. } => ANY,
    Self::ElementWrite { .. } | Self::SetField { .. } | Self::StoreField { .. } => ANY,
    Self::FieldAdd { .. } | Self::Delete { .. } | Self::FieldGetHost { .. } => ANY,
    Self::IndexGetHost { .. } | Self::FieldStoreMiss { .. } => ANY,
    Self::LoadCallee { .. } | Self::TypeofIndex { .. } | Self::TypeofTest { .. } => ANY,
    Self::TypeofString { .. } | Self::AddSite { .. } | Self::NamingSite { .. } => ANY,
    Self::InstanceOf { .. } | Self::DirectArray { .. } | Self::ArrayLength { .. } => ANY,
    Self::TypedLength { .. } | Self::ArrayAppend { .. } => ANY,
    // A counted loop reads and writes its window and may leave to the VM, which raises Lua's errors.
    Self::CountedLoop { .. } => ANY,
    #[cfg(not(stencil_build))]
    Self::SuperConstArrayObject2 { .. } => ANY,
    Self::GuardIdentity { .. } | Self::GuardRealm { .. } => ANY,
    Self::GuardDeclared { .. } | Self::GuardPrototype { .. } | Self::GuardShape { .. } => {
        ANY
    },
    Self::GuardStores { .. } | Self::BackEdge { .. } | Self::IndexSetHelper { .. } => ANY,
    Self::LoadName { .. } | Self::Void { .. } | Self::Unary { .. } => ANY,
    Self::PropertyKey { .. } | Self::Equality { .. } | Self::Binary { .. } => ANY,
    Self::LoadEnvLocal { .. } | Self::StoreEnvLocal { .. } => ANY,
    Self::ArgumentsLength { .. } | Self::ArgumentGet { .. } | Self::CloneEnv { .. } => ANY,
    Self::GlobalTypeof { .. } | Self::SetFunctionName { .. } | Self::GlobalWrite { .. } => {
        ANY
    },
    Self::GlobalLexicalLoad { .. } | Self::GlobalLexicalStore { .. } => ANY,
    Self::Protocol { .. } | Self::ForInNext { .. } | Self::EnumeratedGet { .. } => ANY,
    Self::IteratorCleanupPush { .. } | Self::IteratorCleanupPop { .. } => ANY,
    Self::StringCaseIndex { .. } | Self::SpreadCall { .. } | Self::SuperCall { .. } => ANY,
    Self::Throw { .. } | Self::ElementReadOperand { .. } | Self::IncDecLocal { .. } => ANY,
    Self::LoadCapture { .. } | Self::StoreCapture { .. } => ANY,
    #[cfg(not(stencil_build))]
    Self::WasmFloat { .. } | Self::WasmInt { .. } | Self::WasmJump { .. } => ANY,
    #[cfg(not(stencil_build))]
    Self::BranchTable { .. } | Self::WasmState { .. } | Self::WasmAccess { .. } => ANY,
    #[cfg(not(stencil_build))]
    Self::WasmVector { .. } => ANY,
    Self::Prologue { .. } | Self::BodyEntry { .. } => ANY,
}

/// The effect row of an allocation: a fresh record's writes, widened by what the allocation reads or promotes.
const fn allocation_effects(allocation: &Allocation) -> Effects {
    match allocation {
        // A closure promotes the activation's captured locals into its environment.
        Allocation::Closure { .. } => fresh_record_effects().union(writes(Region::Frame)),
        // A callee-argument regexp literal reads its callee register, and its shared object's
        // `lastIndex` and the proofs it is kept under (`Vm::regexp_literal_argument_of`).
        Allocation::RegExp {
            callee: Some(_), ..
        } => fresh_record_effects()
            .union(reads(Region::Frame))
            .union(reads(Region::ObjectSlots))
            .union(reads(Region::ShapeWord))
            .union(reads(Region::Records)),
        Allocation::Empty
        | Allocation::Array { .. }
        | Allocation::RegExp { callee: None, .. }
        | Allocation::ConstArray { .. } => fresh_record_effects(),
        Allocation::ObjectLiteral { .. }
        | Allocation::ObjectPair { .. }
        | Allocation::ArrayOf { .. }
        | Allocation::Template { .. } => fresh_record_effects().union(reads(Region::Frame)),
        Allocation::Concat { .. } => ANY,
    }
}

/// The effect row of a fresh record: it allocates and writes the heap's record metadata and the record's own words.
const fn fresh_record_effects() -> Effects {
    writes(Region::HeapMeta)
        .union(writes(Region::ObjectSlots))
        .union(writes(Region::Records))
        .union(writes(Region::ShapeWord))
        .union(writes(Region::Payload))
        .union(Effects::ALLOCATES)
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
