//! The arena bases an interpreter stage resolves arena ids against: one base per `Table` an
//! operation addresses, read from the heap the stage was built over.

use crate::staged::Table;

/// Heap bases captured by an interpreter stage. The layout table is process-wide.
#[derive(Clone, Copy, Default)]
pub struct Arenas {
    values: u64,
    objects: u64,
    arrays: u64,
    extras: u64,
    elements: u64,
    environment: u64,
    functions: u64,
    strings: u64,
    iterators: u64,
    collections: u64,
    latin1: u64,
    wide: u64,
}

impl Arenas {
    /// The twelve bases of the arenas an id resolves against, each read as `Heap::reading` reads it: the
    /// property values, object records, array records, extras records, element runs, environment runs,
    /// function records, string records, iterator records, collection records, and the Latin-1 and wide
    /// unit arenas (zero where the heap has none).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn of(
        values: &crate::value_vec::ValueArena,
        objects: u64,
        arrays: u64,
        extras: &crate::heap::extras_arena::ExtrasArena,
        elements: &crate::heap::ElementArena,
        environment: &crate::heap::EnvironmentRuns,
        functions: u64,
        (strings, iterators, collections): (u64, u64, u64),
        (latin1, wide): (u64, u64),
    ) -> Self {
        Self {
            values: values.values_base() as u64,
            objects,
            arrays,
            extras: extras.records_base() as u64,
            elements: elements.base() as u64,
            environment: environment.base() as u64,
            functions,
            strings,
            iterators,
            collections,
            latin1,
            wide,
        }
    }

    /// Match the static table directly so a row only materializes the base it reads.
    /// An indirect slot lookup forces the entire snapshot onto the stack across crates.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn base(&self, table: Table) -> u64 {
        match table {
            Table::PropertyValues => self.values,
            Table::ObjectRecords => self.objects,
            Table::ArrayRecords => self.arrays,
            Table::ExtrasRecords => self.extras,
            Table::ElementRuns => self.elements,
            Table::EnvironmentRuns => self.environment,
            Table::FunctionRecords => self.functions,
            Table::StringRecords => self.strings,
            Table::IteratorRecords => self.iterators,
            Table::CollectionRecords => self.collections,
            Table::LatinUnits => self.latin1,
            Table::WideUnits => self.wide,
            Table::Layouts => crate::heap::layouts::table_base() as u64,
        }
    }
}
