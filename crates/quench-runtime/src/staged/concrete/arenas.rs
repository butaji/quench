//! The arena bases an interpreter stage resolves arena ids against: one base per `Table` an
//! operation addresses, read from the heap the stage was built over.

use crate::staged::Table;

/// The heap an interpreter stage resolves arena ids against: one pointer, each base read when an
/// operation addresses its table. A row builds its stage at entry, and a snapshot of every base
/// there was a dozen loads and stack stores on every run that the row's miss path kept alive;
/// a pointer is one register. The layout table is process-wide. A default stage reads no arena.
#[derive(Clone, Copy)]
pub struct Arenas {
    heap: *const crate::heap::Heap,
}

impl Default for Arenas {
    fn default() -> Self {
        Self { heap: std::ptr::null() }
    }
}

impl Arenas {
    /// The arenas of `heap`, which outlives the stage.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of(heap: &crate::heap::Heap) -> Self {
        Self { heap }
    }

    /// Match the static table directly so a row only materializes the base it reads.
    /// An indirect slot lookup forces the entire snapshot onto the stack across crates.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn base(&self, table: Table) -> u64 {
        debug_assert!(!self.heap.is_null(), "a default stage reads no arena");
        // SAFETY: a stage over a heap (`of`) lives within the heap's borrow.
        let heap = unsafe { &*self.heap };
        let record = |base: Option<*const u8>| base.map_or(0, |base| base as u64);
        match table {
            Table::PropertyValues => heap.properties.values_base() as u64,
            Table::ObjectRecords => record(heap.object_record_base().map(<*const _>::cast)),
            Table::ArrayRecords => record(heap.array_record_base().map(<*const _>::cast)),
            Table::ExtrasRecords => heap.live_bases().extras,
            Table::ElementRuns => heap.live_bases().elements,
            Table::FunctionRecords => record(heap.function_record_base().map(<*const _>::cast)),
            Table::StringRecords => record(heap.string_record_base()),
            Table::IteratorRecords => record(heap.iterator_record_base().map(<*const _>::cast)),
            Table::CollectionRecords => record(heap.collection_record_base()),
            Table::LatinUnits => heap.live_bases().latin1,
            Table::WideUnits => heap.live_bases().wide,
            Table::Layouts => crate::heap::layouts::table_base() as u64,
        }
    }
}
