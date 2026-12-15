//! What an operation reads, writes and may do, as data (Stage v2): the alias regions a native
//! load or store belongs to, and one effect type, `Effects`, which every opcode row declares
//! (`bytecode::opcode_rows`) and every `Operation` has. A specializer reads them to keep facts
//! across operations (a fact about a region survives until an operation that writes the region);
//! the bytecode rewrites read whether an instruction writes the heap, throws or leaves its line.

pub use super::region::Region;
use super::{Allocation, CallOperation, Operation};

/// A set of regions, one bit each, so a fact's invalidation is a mask intersection.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RegionSet(pub(crate) u16);

impl RegionSet {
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
}

/// Bit positions and masks inside [`Effects`].
const READS_SHIFT: u32 = 0;
const WRITES_SHIFT: u32 = u16::BITS;
const REGION_MASK: u64 = u16::MAX as u64;
const REGION_WORD_BITS: u32 = u16::BITS * 2;
const ALLOC_BIT: u64 = 1 << REGION_WORD_BITS;
const COLLECT_BIT: u64 = ALLOC_BIT << 1;
const CALLS_JS_BIT: u64 = COLLECT_BIT << 1;
const THROWS_BIT: u64 = CALLS_JS_BIT << 1;
const CONTROL_BIT: u64 = THROWS_BIT << 1;
const ALL_FLAGS: u64 = ALLOC_BIT | COLLECT_BIT | CALLS_JS_BIT | THROWS_BIT | CONTROL_BIT;
const ALL_REGIONS: u64 = (REGION_MASK << READS_SHIFT) | (REGION_MASK << WRITES_SHIFT);

/// An operation's effect row, bit-packed into one `u64` (16-bit read region mask, 16-bit write
/// region mask, and 5 effect flags) so `union` and `includes` compile to single integer ops.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Effects(u64);

const _: () = assert!(core::mem::size_of::<Effects>() == core::mem::size_of::<u64>());

impl Effects {
    pub const NONE: Self = Self(0);

    /// An opcode row that reads the heap.
    pub const HEAP_READ: Self = Self::from_reads(RegionSet::HEAP);

    /// An opcode row that writes the heap.
    pub const HEAP_WRITE: Self = Self::from_writes(RegionSet::HEAP);

    /// An opcode row whose step may allocate a heap value or call guest code, so it may make a
    /// collection due (`note_allocation`).
    pub const MAY_ALLOC: Self = Self(ALLOC_BIT);

    /// A step that may run guest code: a call, a getter, setter, proxy trap or conversion method, a
    /// resumption.
    pub const CALLS_JS: Self = Self(CALLS_JS_BIT);

    /// A transfer of control: a jump, a return, a throw.
    pub const CONTROL: Self = Self(CONTROL_BIT);

    /// A check that may throw and touches nothing.
    pub const THROWS: Self = Self(THROWS_BIT);

    /// A safepoint: a due collection runs there.
    pub const COLLECTS: Self = Self(COLLECT_BIT);

    /// Everything either row may do.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether this row allows everything `other` may do.
    pub const fn includes(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// This row without [`Self::CALLS_JS`] (for operations like closure creation that allocate and
    /// touch the heap without invoking guest code).
    pub const fn without_calls_js(self) -> Self {
        Self(self.0 & !CALLS_JS_BIT)
    }

    pub const fn from_reads(reads: RegionSet) -> Self {
        Self((reads.0 as u64) << READS_SHIFT)
    }

    pub const fn from_writes(writes: RegionSet) -> Self {
        Self((writes.0 as u64) << WRITES_SHIFT)
    }

    pub const fn with_reads(self, reads: RegionSet) -> Self {
        Self(self.0 | ((reads.0 as u64) << READS_SHIFT))
    }

    pub const fn with_writes(self, writes: RegionSet) -> Self {
        Self(self.0 | ((writes.0 as u64) << WRITES_SHIFT))
    }

    pub const fn reads_set(self) -> RegionSet {
        RegionSet(((self.0 >> READS_SHIFT) & REGION_MASK) as u16)
    }

    pub const fn writes_set(self) -> RegionSet {
        RegionSet(((self.0 >> WRITES_SHIFT) & REGION_MASK) as u16)
    }

    /// Whether the row may write memory other than the frame.
    pub const fn writes_heap(self) -> bool {
        (self.writes_set().0 & RegionSet::HEAP.0) != 0
    }

    /// Whether the row may read memory other than the frame.
    pub const fn reads_heap(self) -> bool {
        (self.reads_set().0 & RegionSet::HEAP.0) != 0
    }

    pub const fn may_alloc(self) -> bool {
        (self.0 & ALLOC_BIT) != 0
    }

    pub const fn may_collect(self) -> bool {
        (self.0 & COLLECT_BIT) != 0
    }

    pub const fn may_call_js(self) -> bool {
        (self.0 & CALLS_JS_BIT) != 0
    }

    pub const fn may_throw(self) -> bool {
        (self.0 & THROWS_BIT) != 0
    }

    pub const fn is_control(self) -> bool {
        (self.0 & CONTROL_BIT) != 0
    }

    pub const fn reads(region: Region) -> Self {
        Self::from_reads(RegionSet::of(region))
    }

    pub const fn writes(region: Region) -> Self {
        Self::from_writes(RegionSet::of(region))
    }

    /// Projects these detailed staged effects down to the coarse `quench_rows::Effects` summary
    /// used for trace commutation and combinator checks.
    #[cfg(not(stencil_build))]
    pub const fn row_effects(self) -> quench_rows::Effects {
        use quench_rows::Effects as Row;
        let mut out = Row::PURE;
        if self.reads_heap() {
            out = out.union(Row::READS_HEAP);
        }
        if self.writes_heap() {
            out = out.union(Row::WRITES_HEAP);
        }
        if self.may_alloc() || self.may_collect() {
            out = out.union(Row::ALLOCATES);
        }
        if self.may_throw() || self.may_call_js() {
            out = out.union(Row::MAY_THROW);
        }
        if self.is_control() || self.may_call_js() {
            out = out.union(Row::CONTROL);
        }
        out
    }

    /// An element read: the elements, and a getter or proxy trap its host arm may run.
    pub const ELEMENT_READ: Self = Self::reads(Region::Elements)
        .union(Self::CALLS_JS)
        .union(Self::THROWS);

    /// A planned field read: the slots, shape, records and payload, and a getter it may run.
    pub const FIELD_READ: Self = Self::from_reads(
        RegionSet::of(Region::ObjectSlots)
            .with(Region::ShapeWord)
            .with(Region::Records)
            .with(Region::Payload),
    )
    .union(Self::CALLS_JS)
    .union(Self::THROWS);

    /// An operation that may run guest code or collect: it reads and writes every region, and may
    /// leave its line.
    pub const ANY: Self = Self(ALL_REGIONS | ALL_FLAGS);
}

/// The regions whose writes change an object's shape, form or prototype link, or the storage they point into: the
/// layout word, the payload and records words, and array elements (their storage form).
const SHAPE_REGIONS: RegionSet = RegionSet::of(Region::ShapeWord)
    .with(Region::Payload)
    .with(Region::Records)
    .with(Region::Elements);

/// The regions whose writes change a value a caller may have read: object slots, cells and elements.
const SLOT_REGIONS: RegionSet = RegionSet::of(Region::ObjectSlots).with(Region::Cells).with(Region::Elements);

/// What a call of a body whose rows sum to `effects` may do to a caller's proofs (`CallEffects`): guest code it may
/// run is unknown, else the regions its writes reach decide.
pub(crate) const fn call_effects(effects: Effects) -> quench_rows::effects::CallEffects {
    if effects.may_call_js() {
        return quench_rows::effects::CallEffects::UNKNOWN;
    }
    let written = effects.writes_set().0;
    quench_rows::effects::CallEffects {
        reshapes: written & SHAPE_REGIONS.0 != 0,
        writes_slots: written & SLOT_REGIONS.0 != 0,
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
            && (effects.writes_set().contains(Region::Elements)
                || effects.may_alloc()
                || effects.may_call_js())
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
            fresh_record_effects().with_writes(RegionSet::of(Region::Frame))
        }
        // A callee-argument regexp literal reads its callee register, and its shared object's
        // `lastIndex` and the proofs it is kept under (`Vm::regexp_literal_argument_of`).
        Allocation::RegExp {
            callee: Some(_), ..
        } => fresh_record_effects().with_reads(
            RegionSet::of(Region::Frame)
                .with(Region::ObjectSlots)
                .with(Region::ShapeWord)
                .with(Region::Records),
        ),
        Allocation::Empty
        | Allocation::Array { .. }
        | Allocation::RegExp { callee: None, .. }
        | Allocation::ConstArray { .. } => fresh_record_effects(),
        Allocation::ObjectLiteral { .. }
        | Allocation::ObjectPair { .. }
        | Allocation::ArrayOf { .. }
        | Allocation::Template { .. } => {
            fresh_record_effects().with_reads(RegionSet::of(Region::Frame))
        }
        Allocation::Concat { .. } => Effects::ANY,
    }
}

/// The effect row of a fresh record: it allocates and writes the heap's record metadata and the
/// record's own words.
const fn fresh_record_effects() -> Effects {
    Effects::from_writes(
        RegionSet::of(Region::HeapMeta)
            .with(Region::ObjectSlots)
            .with(Region::Records)
            .with(Region::ShapeWord)
            .with(Region::Payload),
    )
    .union(Effects::MAY_ALLOC)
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
