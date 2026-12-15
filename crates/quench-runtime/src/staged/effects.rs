//! What an operation reads, writes and may do, as data (Stage v2): the memory regions a native load or store belongs
//! to, and the one effect type, `quench_rows::Effects`. The one effect table is the opcode catalog's column
//! (`bytecode::opcode_rows`, read by `Op::effect`); a specializer reads it to keep facts across operations (a fact
//! about a region survives until an operation that writes the region), and the bytecode rewrites read whether an
//! instruction writes the heap, throws or leaves its line.

pub use super::region::Region;
pub use quench_rows::Effects;
use quench_rows::effects::CallEffects;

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
        Region::ObjectSlots { .. } |
        Region::ShapeWord { .. } |
        Region::Elements { .. } |
        Region::HeapMeta { .. } |
        Region::MissCounters { .. } |
        Region::Records { .. } |
        Region::Payload { .. } |
        Region::Cells { .. } |
        Region::EntryCell { .. } |
        Region::LoopEntry { .. } |
        Region::Dispatch { .. } |
        Region::Constants { .. } |
        Region::Invalidation { .. } |
        Region::RecordBases { .. } |
        Region::Fields { .. } => flag,
    }
}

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

