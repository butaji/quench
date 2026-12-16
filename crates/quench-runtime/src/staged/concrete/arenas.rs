//! The arena bases an interpreter stage resolves arena ids against: one base per `Table` an
//! operation addresses, read from the heap the stage was built over.

use crate::staged::Table;

/// Heap bases captured by an interpreter stage. The layout table is process-wide.
#[derive(Clone, Copy, Default)]
pub struct Arenas {
    live: crate::heap::LiveBases,
    values: u64,
    objects: u64,
    arrays: u64,
    functions: u64,
    strings: u64,
    iterators: u64,
    collections: u64,
}

impl Arenas {
    /// A snapshot for resolving existing ids. Unlike native bindings this
    /// cannot publish bases for future runs or allocate unused tables.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of(heap: &crate::heap::Heap) -> Self {
        Self {
            live: heap.live_bases(),
            values: heap.properties.values_base() as u64,
            objects: heap.object_record_base().map_or(0, |base| base as u64),
            arrays: heap.array_record_base().map_or(0, |base| base as u64),
            functions: heap.function_record_base().map_or(0, |base| base as u64),
            strings: heap.string_record_base().map_or(0, |base| base as u64),
            iterators: heap.iterator_record_base().map_or(0, |base| base as u64),
            collections: heap.collection_record_base().map_or(0, |base| base as u64),
        }
    }

    #[cfg(test)]
    pub(crate) fn environment(runs: &crate::heap::EnvironmentRuns) -> Self {
        let mut arenas = Self::default();
        arenas.live.environment = runs.base() as u64;
        arenas
    }

    /// Match the static table directly so a row only materializes the base it reads.
    /// An indirect slot lookup forces the entire snapshot onto the stack across crates.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn base(&self, table: Table) -> u64 {
        match table {
            Table::PropertyValues => self.values,
            Table::ObjectRecords => self.objects,
            Table::ArrayRecords => self.arrays,
            Table::ExtrasRecords => self.live.extras,
            Table::ElementRuns => self.live.elements,
            Table::EnvironmentRuns => self.live.environment,
            Table::FunctionRecords => self.functions,
            Table::StringRecords => self.strings,
            Table::IteratorRecords => self.iterators,
            Table::CollectionRecords => self.collections,
            Table::LatinUnits => self.live.latin1,
            Table::WideUnits => self.live.wide,
            Table::Layouts => crate::heap::layouts::table_base() as u64,
        }
    }
}
