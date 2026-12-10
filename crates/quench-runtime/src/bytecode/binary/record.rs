//! Function records: each record's frame in a program's region of deferred records, the records a
//! load encodes as it finishes its functions, and the packed form an unlowered slot keeps.

use super::*;

pub(super) fn append_to(
    out: &mut BinaryWriter,
    target: &mut Vec<u8>,
    write: impl FnOnce(&mut BinaryWriter),
) -> std::ops::Range<usize> {
    std::mem::swap(&mut out.bytes, target);
    let start = out.bytes.len();
    write(out);
    let end = out.bytes.len();
    std::mem::swap(&mut out.bytes, target);
    start..end
}

/// Writes function `index`'s record (`write_function`) at the end of `out`, and returns whether
/// its names resolve statically, given the facts of the functions encoded before it.
pub(super) fn write_record(
    program: &crate::bytecode::ResidualProgram,
    index: usize,
    static_names: &StaticNames,
    out: &mut BinaryWriter,
) -> bool {
    program.with_record(index, |record| {
        let names_static = record.lazy_flag(crate::bytecode::LazyFlag::StaticNameScope, || {
            record.own_names_resolve_statically(program)
                && enclosing_names_static(program, static_names, record.parent)
        });
        let facts = record.derived_facts(program, names_static);
        write_function(out, record, &program.superinstructions, facts);
        names_static
    })
}

#[inline]
pub(super) fn write_deferred_entry(
    out: &mut BinaryWriter,
    region: &[u8],
    record: std::ops::Range<usize>,
) {
    out.u32(u32::try_from(record.len()).expect("a function record fits u32 bytes"));
    out.u32(u32::try_from(record.start).expect("deferred records fit u32 bytes"));
    out.u64(compact_checksum(&region[record]));
}

/// Whether names resolve statically in a function's enclosing function `parent`
/// (`Function::names_resolve_statically`): `settled` holds the fact of each function encoded
/// so far, which an enclosing function is, as it is compiled first.
pub(super) fn enclosing_names_static(
    program: &crate::bytecode::ResidualProgram,
    settled: &StaticNames,
    parent: Option<u32>,
) -> bool {
    parent.is_none_or(|parent| match settled.get(parent as usize) {
        Some(settled) => settled,
        None => program
            .function_get(parent as usize)
            .is_some_and(|parent| parent.names_resolve_statically(program)),
    })
}

/// Settles the static-name-scope fact of a record its load encoded with the function's own
/// (`LoadEncoding::add`), which holds only where it holds in the `enclosing` functions too.
pub(super) fn settle_static_name_scope(record: &mut [u8], enclosing: bool) -> bool {
    let at = record.len() - RECORD_DERIVED_FACTS_SIZE;
    let field: &mut [u8; RECORD_DERIVED_FACTS_SIZE] = (&mut record[at..])
        .try_into()
        .expect("a record ends with its derived facts");
    let mut facts = u32::from_le_bytes(*field);
    if !enclosing {
        facts &= !DerivedFact::StaticNameScope.bit();
        *field = facts.to_le_bytes();
    }
    facts & DerivedFact::StaticNameScope.bit() != 0
}

/// Whether a load encodes the functions it releases unlowered, so their first read lowers them
/// as it lowers every other unlowered record (`ResidualProgram::archived_record`): only the
/// functions that run pay for lowering. A `verify-replay` build lowers each at its load, to
/// compare its replays with (`Compiler::settle_early`).
pub(crate) const LOAD_RECORDS_UNLOWERED: bool = !cfg!(feature = "verify-replay");

/// Each load-encoded function's record range in the region, by function id: the ids are the
/// program's dense function indices, so the table is a flat array. An unlowered record
/// (`LOAD_RECORDS_UNLOWERED`) carries no derived facts, so the table holds whether its own names
/// resolve statically.
#[derive(Default)]
pub(super) struct RecordRanges {
    ranges: Vec<Option<std::ops::Range<u32>>>,
    own_names_static: crate::bitset::BitSet,
}

impl RecordRanges {
    pub(super) fn insert(&mut self, id: u32, range: std::ops::Range<u32>, own_names_static: bool) {
        let slot = id as usize;
        if self.ranges.len() <= slot {
            self.ranges.resize(slot + 1, None);
        }
        self.ranges[slot] = Some(range);
        if own_names_static {
            self.own_names_static.insert_growing(slot);
        }
    }

    #[inline]
    pub(super) fn get(&self, id: u32) -> Option<&std::ops::Range<u32>> {
        self.ranges.get(id as usize)?.as_ref()
    }

    #[inline]
    pub(super) fn contains(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    /// Whether names resolve statically in load record `id` itself, its enclosing functions aside.
    pub(super) fn own_names_static(&self, id: u32) -> bool {
        self.own_names_static.contains(id as usize)
    }
}

/// Whether names resolve statically in each function encoded so far: the set's bound is the
/// number of functions encoded, and a member is one whose names do.
#[derive(Default)]
pub(super) struct StaticNames(crate::bitset::BitSet);

impl StaticNames {
    #[inline]
    pub(super) fn push(&mut self, flag: bool) {
        let index = self.0.len();
        self.0.grow(index + 1);
        if flag {
            self.0.insert(index);
        }
    }

    #[inline]
    pub(super) fn get(&self, index: usize) -> Option<bool> {
        (index < self.0.len()).then(|| self.0.contains(index))
    }
}

/// The compile-cache records of the functions a compilation finishes and releases during its
/// load (`Compiler::finish_early`), each encoded as its function is finished: the program's
/// compact encoding extends their region (`encode_program`) instead of compiling every
/// released function again to write it.
pub(crate) struct LoadEncoding {
    /// The records, one after another in the order their functions finished, under compact
    /// atom ids, which the program's encoding continues.
    pub(super) out: BinaryWriter,
    /// Each encoded function's record in the region.
    pub(super) records: RecordRanges,
}

impl Default for LoadEncoding {
    fn default() -> Self {
        Self {
            out: BinaryWriter::with_atoms(AtomEncoding::Compact(CompactAtoms::default())),
            records: Default::default(),
        }
    }
}

impl LoadEncoding {
    /// Encodes the record of finished function `id`. Whether names resolve statically in it
    /// reads its enclosing functions, which are not finished yet: the record holds the
    /// function's own fact, which the program's encoding settles.
    pub(crate) fn add(&mut self, id: u32, function: &Function, tables: &impl FactTables) {
        let start = self.out.bytes.len();
        let own_names_static = function.own_names_resolve_statically(tables);
        let facts = if LOAD_RECORDS_UNLOWERED {
            0
        } else {
            function.derived_facts(tables, own_names_static)
        };
        self.out.unlowered = LOAD_RECORDS_UNLOWERED;
        write_function(&mut self.out, function, tables.superinstructions(), facts);
        self.out.unlowered = false;
        let range = u32::try_from(start)
            .ok()
            .zip(u32::try_from(self.out.bytes.len()).ok());
        let (start, end) = range.expect("encoded records fit u32 bytes");
        self.records.insert(id, start..end, own_names_static);
    }

    /// Names function `id`'s record by `atom`, as its load names a function it released
    /// before naming it (`FunctionTable::name_released`).
    #[inline]
    pub(crate) fn name(&mut self, id: u32, atom: u32) {
        let Some(range) = self.records.get(id) else {
            return;
        };
        let at = range.start as usize + RECORD_INFERRED_NAME_AT;
        let encoded = self.out.encoded_atom(atom);
        self.out.bytes[at..at + size_of::<u32>()].copy_from_slice(&encoded.to_le_bytes());
    }
}

/// A program's `LoadEncoding` until its first compact encoding takes it. A clone, which its
/// owner may change, starts without one: its encoding compiles its released records again.
#[derive(Default)]
pub(crate) struct LoadRecords(std::cell::Cell<Option<Box<LoadEncoding>>>);

impl LoadRecords {
    #[inline]
    pub(crate) fn new(encoding: Option<LoadEncoding>) -> Self {
        Self(std::cell::Cell::new(encoding.map(Box::new)))
    }

    #[inline]
    pub(super) fn take(&self) -> Option<Box<LoadEncoding>> {
        self.0.take()
    }
}

impl Clone for LoadRecords {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for LoadRecords {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoadRecords")
            .finish_non_exhaustive()
    }
}

/// An unlowered record in the compact form its slot keeps until the function's first read
/// (`FunctionSlot::unlowered`): LEB128 integers under the program's own atom ids, without the
/// memos a lowered record's encoding carries. Most loaded functions never run, and this form
/// takes about half the bytes of the record.
pub(crate) fn pack_unlowered(function: &Function) -> Box<PackedUnlowered> {
    let mut out = BinaryWriter::new();
    out.packed = true;
    out.bytes.reserve(
        PACKED_RESERVE_BYTES
            + PACKED_BYTES_PER_RECORD * (function.code.len() + function.wide.len()),
    );
    write_function(&mut out, function, &[], 0);
    Box::new(PackedUnlowered {
        bytes: out.bytes.into_boxed_slice(),
        name_bindings: function.name_bindings.clone(),
    })
}

/// Whether `a` and `b` pack to the same bytes: a debug check that two records agree.
#[inline]
pub(crate) fn packs_alike(a: &Function, b: &Function) -> bool {
    pack_unlowered(a).bytes == pack_unlowered(b).bytes
}

/// `pack_unlowered`'s record, over `header`: the slot's header, which holds the fields a packed
/// record leaves out (`write_function`).
pub(crate) fn unpack_unlowered(
    packed: &PackedUnlowered,
    header: &crate::bytecode::FunctionHeader,
) -> Function {
    let mut input = BinaryReader::new(&packed.bytes);
    input.packed = true;
    let mut function = read_function(&mut input, Some(header))
        .unwrap_or_else(|error| panic!("a packed unlowered record decodes: {error}"));
    function.name_bindings = packed.name_bindings.clone();
    function
}

/// An unlowered record's packed bytes and its name bindings, which share their captured scopes
/// with the records of the functions around it.
#[derive(Clone)]
pub(crate) struct PackedUnlowered {
    bytes: Box<[u8]>,
    name_bindings: crate::bytecode::NameBindings,
}

impl std::fmt::Debug for PackedUnlowered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PackedUnlowered")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

/// A deferred record of `records`' program (`decode_program`), decoded for function `index`;
/// `None` when the function's record was not deferred.
pub(crate) fn decode_deferred_function(
    records: &crate::bytecode::EncodedRecords,
    index: usize,
) -> Option<Result<Function, String>> {
    let record = (*records.ranges.get(index)?)?;
    let start = record.start as usize;
    let bytes = records
        .bytes
        .as_ref()
        .as_ref()
        .get(start..start + record.length())?;
    if compact_checksum(bytes) != record.checksum {
        return Some(Err("deferred record checksum mismatch".into()));
    }
    let mut reader = BinaryReader {
        bytes,
        cursor: 0,
        atoms: records.atoms.clone(),
        packed: false,
        unlowered: record.unlowered(),
    };
    Some(read_function(&mut reader, None).and_then(|function| {
        reader.finish()?;
        if !record.unlowered()
            && (function.code.is_empty() || !crate::bytecode::control_flow::is_bounded(&function))
        {
            return Err("unbounded deferred function bytecode".into());
        }
        Ok(function)
    }))
}

/// The bytes of function `index`'s deferred record, when it has one.
pub(crate) fn deferred_record_bytes(
    records: &crate::bytecode::EncodedRecords,
    index: usize,
) -> Option<&[u8]> {
    let record = (*records.ranges.get(index)?)?;
    let start = record.start as usize;
    records
        .bytes
        .as_ref()
        .as_ref()
        .get(start..start + record.length())
}
