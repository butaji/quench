//! The alias region and mutability of a memory access, as data. Its own file, so the b-jit
//! stencil build (`quench-bjit/stencils`) includes the same vocabulary the interpreter and the
//! specializers use: a specializer tags each access with it, the interpreter ignores it.
use crate::bytecode::Atom;

/// An alias region of memory: an access to one never aliases an access to another, so two
/// regions own disjoint words. A word has one region wherever it is read or written.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Region {
    /// The activation's register and local slots, and the call records on the lane stack.
    Frame,
    /// Property values of objects: a run in the arena, or the values an extras block holds.
    ObjectSlots,
    /// An object record's layout id, the one word of its header it keeps (`heap::layouts`):
    /// shape, storage form, prototype link and flags. Every read and write of it is in this
    /// region, so one load of it serves every header fact a body asks of the record.
    ShapeWord,
    /// Dense and typed array elements, and the backing header that counts them.
    Elements,
    /// Heap bookkeeping: allocation runs, tables, collection state, site cache entries, the
    /// property arena's header and the call-target cache.
    HeapMeta,
    /// Per-site feedback counters.
    MissCounters,
    /// An object record's words other than its layout id and payload (an array's backing
    /// pointer).
    Records,
    /// An object record's payload word: the arena or extras pointer, or the narrow values packed
    /// in it.
    Payload,
    /// Environment storage: a captured-variable run and its header.
    Cells,
    /// A function's entry cell, which native callers read to admit a call, and the recovery
    /// space it names.
    EntryCell,
    /// The loop entry record a loop's run reads: written before the run, never during it.
    LoopEntry,
    /// The call context, step dispatch and result words native code leaves through.
    Dispatch,
    /// The frozen constant pool an image materializes once at load.
    Constants,
    /// The code's invalidation word: written only by a retirement.
    Invalidation,
    /// The dispatch's record-reservation bases: set when a native run is entered, and a
    /// reservation never moves while the run executes.
    RecordBases,
    /// A sealed record's field word (`optic::PlaceLens`): its region is the property
    /// the word holds where the access names one (`Access::property`), else its byte offset in the
    /// record, so a field of one word never aliases a field of another, whatever the record.
    Fields,
}

/// Whether any operation can change the memory an access reads while compiled code runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mutability {
    Mutable,
    /// Nothing changes it while code runs, so a load of it may move and merge freely.
    Readonly,
}

/// What a specializer proves of a memory access: the region it belongs to and whether the
/// memory is read-only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Access {
    pub region: Region,
    pub mutability: Mutability,
    /// The property atom a field word holds (`Region::Fields`): a sealed object's class is fixed at
    /// its allocation and holds one property per word, so words of two properties never alias.
    pub property: Option<Atom>,
}

impl Access {
    /// This access, of the word that holds `property` (`Access::property`).
    #[inline]
    pub const fn holding(self, property: Option<Atom>) -> Access {
        Access { property, ..self }
    }
}

impl Region {
    /// Every region, in declaration order: an index into it is the region's number.
    pub const ALL: &'static [Region] = &[
        Self::Frame,
        Self::ObjectSlots,
        Self::ShapeWord,
        Self::Elements,
        Self::HeapMeta,
        Self::MissCounters,
        Self::Records,
        Self::Payload,
        Self::Cells,
        Self::EntryCell,
        Self::LoopEntry,
        Self::Dispatch,
        Self::Constants,
        Self::Invalidation,
        Self::RecordBases,
        Self::Fields,
    ];

    // Inlined into every `Concrete` read: an access tag the interpreter ignores must cost nothing,
    // and a plain call would cross codegen units.
    #[inline(always)]
    pub const fn mutable(self) -> Access {
        Access {
            region: self,
            mutability: Mutability::Mutable,
            property: None,
        }
    }

    #[inline(always)]
    pub const fn readonly(self) -> Access {
        Access {
            region: self,
            mutability: Mutability::Readonly,
            property: None,
        }
    }
}

/// An effect holds one read and one write bit per region, so the regions fit its region bits.
#[cfg(not(stencil_build))]
const _: () = assert!(Region::ALL.len() <= quench_rows::effects::REGION_SLOTS as usize);
