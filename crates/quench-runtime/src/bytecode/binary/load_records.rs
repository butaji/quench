//! The compile-cache records a load encodes for the functions it finishes and releases, and the
//! packed form an unlowered record keeps in its slot (`binary.rs`).
use super::*;

/// The compile-cache records of the functions a compilation finishes and releases during its
/// load (`Compiler::finish_early`), each encoded as its function is finished: the program's
/// compact encoding extends their region (`encode_program`) instead of compiling every
/// released function again to write it.
pub(crate) struct LoadEncoding {
    /// The records, one after another in the order their functions finished, under compact
    /// atom ids, which the program's encoding continues.
    pub(super) out: BinaryWriter,
    /// Each encoded function's record in the region.
    pub(super) records: rustc_hash::FxHashMap<u32, std::ops::Range<u32>>,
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
        let facts = function.derived_facts(tables, function.own_names_resolve_statically(tables));
        write_function(&mut self.out, function, tables.superinstructions(), facts);
        let range = u32::try_from(start).ok().zip(u32::try_from(self.out.bytes.len()).ok());
        let (start, end) = range.expect("encoded records fit u32 bytes");
        self.records.insert(id, start..end);
    }

    /// Names function `id`'s record by `atom`, as its load names a function it released
    /// before naming it (`FunctionTable::name_released`).
    pub(crate) fn name(&mut self, id: u32, atom: u32) {
        let Some(range) = self.records.get(&id) else {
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
    pub(crate) fn new(encoding: Option<LoadEncoding>) -> Self {
        Self(std::cell::Cell::new(encoding.map(Box::new)))
    }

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
        formatter.debug_struct("LoadRecords").finish_non_exhaustive()
    }
}

/// An unlowered record in the compact form its slot keeps until the function's first read
/// (`FunctionSlot::unlowered`): LEB128 integers under the program's own atom ids, without the
/// memos a lowered record's encoding carries. Most loaded functions never run, and this form
/// takes about half the bytes of the record.
pub(crate) fn pack_unlowered(function: &Function) -> Box<PackedUnlowered> {
    let mut out = BinaryWriter::new();
    out.packed = true;
    out.bytes.reserve(PACKED_RESERVE_BYTES + PACKED_BYTES_PER_RECORD * (function.code.len() + function.wide.len()));
    write_function(&mut out, function, &[], 0);
    Box::new(PackedUnlowered { bytes: out.bytes.into_boxed_slice(), name_bindings: function.name_bindings.clone() })
}

/// Whether `a` and `b` pack to the same bytes: a debug check that two records agree.
pub(crate) fn packs_alike(a: &Function, b: &Function) -> bool {
    pack_unlowered(a).bytes == pack_unlowered(b).bytes
}

/// `pack_unlowered`'s record, over `header`: the slot's header, which holds the fields a packed
/// record leaves out (`write_function`).
pub(crate) fn unpack_unlowered(packed: &PackedUnlowered, header: &super::super::FunctionHeader) -> Function {
    let mut input = BinaryReader::new(&packed.bytes);
    input.packed = true;
    let mut function = read_function(&mut input, Some(header)).unwrap_or_else(|error| panic!("a packed unlowered record decodes: {error}"));
    function.name_bindings = packed.name_bindings.clone();
    function
}

/// An unlowered record's packed bytes and its name bindings, which share their captured scopes
/// with the records of the functions around it.
#[derive(Clone)]
pub(crate) struct PackedUnlowered {
    bytes: Box<[u8]>,
    name_bindings: super::super::NameBindings,
}

impl std::fmt::Debug for PackedUnlowered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("PackedUnlowered").field("bytes", &self.bytes.len()).finish_non_exhaustive()
    }
}


/// Where `write_function` writes a record's inferred name: after its parent and its name,
/// one u32 each.
pub(super) const RECORD_INFERRED_NAME_AT: usize = 2 * size_of::<u32>();

/// The size of the derived facts `write_function` ends a record with.
pub(super) const RECORD_DERIVED_FACTS_SIZE: usize = size_of::<u32>();
