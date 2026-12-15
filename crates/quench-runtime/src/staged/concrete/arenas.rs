//! The arena bases an interpreter stage resolves arena ids against: one base per `Table` an
//! operation addresses, read from the heap the stage was built over.

use crate::staged::Table;

/// The slots of the arena bases in `Arenas`, each named by the table that addresses it.
const PROPERTY_VALUES_SLOT: usize = 0;
const OBJECT_RECORDS_SLOT: usize = 1;
const ARRAY_RECORDS_SLOT: usize = 2;
const EXTRAS_RECORDS_SLOT: usize = 3;
const ELEMENT_RUNS_SLOT: usize = 4;
const ENVIRONMENT_RUNS_SLOT: usize = 5;
const FUNCTION_RECORDS_SLOT: usize = 6;
const STRING_RECORDS_SLOT: usize = 7;
const ITERATOR_RECORDS_SLOT: usize = 8;
const COLLECTION_RECORDS_SLOT: usize = 9;
const LATIN_UNITS_SLOT: usize = 10;
const WIDE_UNITS_SLOT: usize = 11;

/// The slot of the record and run arenas' bases: the property values, object, array, extras and
/// element arenas, the environment runs and the function records.
fn record_slot(table: Table) -> Option<usize> {
    match table {
        Table::PropertyValues => Some(PROPERTY_VALUES_SLOT),
        Table::ObjectRecords => Some(OBJECT_RECORDS_SLOT),
        Table::ArrayRecords => Some(ARRAY_RECORDS_SLOT),
        Table::ExtrasRecords => Some(EXTRAS_RECORDS_SLOT),
        Table::ElementRuns => Some(ELEMENT_RUNS_SLOT),
        Table::EnvironmentRuns => Some(ENVIRONMENT_RUNS_SLOT),
        Table::FunctionRecords => Some(FUNCTION_RECORDS_SLOT),
        _ => None,
    }
}

/// The slot of the string, iterator and collection record arenas' bases and of the unit arenas.
fn unit_slot(table: Table) -> Option<usize> {
    match table {
        Table::StringRecords => Some(STRING_RECORDS_SLOT),
        Table::IteratorRecords => Some(ITERATOR_RECORDS_SLOT),
        Table::CollectionRecords => Some(COLLECTION_RECORDS_SLOT),
        Table::LatinUnits => Some(LATIN_UNITS_SLOT),
        Table::WideUnits => Some(WIDE_UNITS_SLOT),
        _ => None,
    }
}

/// The slot `table`'s base is held in, where an arena holds it.
fn arena_slot(table: Table) -> Option<usize> {
    record_slot(table).or_else(|| unit_slot(table))
}

/// The arena bases the reads of an arena id resolve against, in `Table` order: the property values,
/// object records, array records, extras records, element runs, environment runs, function records,
/// string records, iterator records, collection records, Latin-1 units and wide units.
#[derive(Clone, Copy, Default)]
pub struct Arenas([u64; 12]);

impl Arenas {
    /// The twelve bases of the arenas an id resolves against, each read as `Heap::reading` reads it: the
    /// property values, object records, array records, extras records, element runs, environment runs,
    /// function records, string records, iterator records, collection records, and the Latin-1 and wide
    /// unit arenas (zero where the heap has none).
    #[inline(always)]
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
            elements: elements.runs_base() as u64,
            environment: environment.base() as u64,
            functions,
            strings,
            iterators,
            collections,
            latin1,
            wide,
        }
    }

    /// Resolve the row's static table before the concrete step is emitted.
    #[inline(always)]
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
