//! Function records: each record's frame in a program's region of deferred records, the records a
//! load encodes as it finishes its functions, and the packed form an unlowered slot keeps.

use super::*;

pub(super) fn append_to(
    out: &mut BinaryWriter,
    target: &mut Vec<u8>,
    write: impl FnOnce(&mut BinaryWriter),
) -> std::ops::Range<usize> {
    std::mem::swap(&mut out.wire.bytes, target);
    let start = out.wire.bytes.len();
    write(out);
    let end = out.wire.bytes.len();
    std::mem::swap(&mut out.wire.bytes, target);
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
    out.wire.u64(compact_checksum(&region[record]));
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

/// An unlowered record in the compact form its slot keeps until the function's first read
/// (`FunctionSlot::unlowered`): LEB128 integers under the program's own atom ids, without the
/// memos a lowered record's encoding carries. Most loaded functions never run, and this form
/// takes about half the bytes of the record.
pub(crate) fn pack_unlowered(function: &Function) -> Box<PackedUnlowered> {
    let mut out = BinaryWriter::new();
    out.packed = true;
    out.wire.bytes.reserve(
        PACKED_RESERVE_BYTES
            + PACKED_BYTES_PER_RECORD * (function.code.len() + function.wide.len()),
    );
    write_function(&mut out, function, &[], 0);
    Box::new(PackedUnlowered {
        bytes: out.wire.finish().into_boxed_slice(),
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
        wire: crate::wire::WireReader::new(bytes),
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

