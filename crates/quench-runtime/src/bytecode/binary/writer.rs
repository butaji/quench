//! The encoder's byte sink: LEB128 and fixed-width integers, atoms under the encoding's ids,
//! and instructions, as a body or a packed record writes them.

use super::*;
use crate::wire::WireWriter;
use quench_layout::leb128;

pub(crate) struct BinaryWriter {
    pub(crate) wire: WireWriter,
    pub(crate) atoms: AtomEncoding,
    /// LEB128 integers, for records kept in memory (`pack_unlowered`), not in the cache.
    pub(crate) packed: bool,
    /// An unlowered record (`encode_program`): without the memos a lowered one carries, which
    /// its first read derives after lowering it.
    pub(crate) unlowered: bool,
}

/// How an encoding names atoms: by the program's own ids, or by their positions in a compact
/// table of the atoms it uses, in first-use order (`encode_compact_program`).
pub(crate) enum AtomEncoding {
    Program,
    Compact(CompactAtoms),
    /// The program's own ids, which name its reader's atoms too: a snapshot's programs share
    /// their VM's atom table, so only its length is written (`encode_snapshot_program`).
    Shared,
}

#[derive(Default)]
pub(crate) struct CompactAtoms {
    /// Each atom's position in `order`, indexed by the atom's id; `None` until it is first used.
    pub(crate) positions: Vec<Option<u32>>,
    pub(crate) order: Vec<u32>,
}

#[rustfmt::skip]
impl BinaryWriter {
    #[inline]
    pub(crate) fn new() -> Self { Self::with_atoms(AtomEncoding::Program) }
    #[inline]
    pub(crate) fn with_atoms(atoms: AtomEncoding) -> Self { Self { wire: WireWriter::new(), atoms, packed: false, unlowered: false } }
    #[inline]
    pub(crate) fn leb(&mut self, value: u32) { leb128::put_uleb(&mut self.wire.bytes, u64::from(value)); }
    #[inline]
    pub(crate) fn atom(&mut self, atom: Atom) {
        let encoded = self.encoded_atom(atom.raw());
        self.u32(encoded);
    }
    /// The id the encoding names `atom` by.
    pub(crate) fn encoded_atom(&mut self, atom: u32) -> u32 {
        match &mut self.atoms {
            AtomEncoding::Program | AtomEncoding::Shared => atom,
            AtomEncoding::Compact(compact) => {
                // A static atom is named by its id, which every build agrees on; the others by
                // their position in `order`, after the static ids.
                if (atom as usize) < STATIC_COUNT {
                    return atom;
                }
                let id = atom as usize;
                if compact.positions.len() <= id {
                    compact.positions.resize(id + 1, None);
                }
                let position = *compact.positions[id].get_or_insert_with(|| {
                    compact.order.push(atom);
                    compact.order.len() as u32 - 1
                });
                STATIC_COUNT as u32 + position
            }
        }
    }
    #[inline]
    pub(crate) fn option_atom(&mut self, atom: Option<Atom>) { match atom { Some(atom) => self.atom(atom), None => self.u32(u32::MAX) } }
    #[inline]
    pub(crate) fn atom_pair(&mut self, value: (Atom, u16)) { self.atom(value.0); self.u16(value.1); }
    #[inline]
    pub(crate) fn optional_atom_pair(&mut self, value: Option<(Atom, u16)>) { self.u8(value.is_some() as u8); if let Some(value) = value { self.atom_pair(value); } }
    /// An instruction, whose immediate is an atom when it names one.
    #[inline]
    pub(crate) fn instruction(&mut self, op: Op, a: u16, b: u16, c: u16, imm: u32) {
        if self.packed {
            return self.packed_instruction(op, a, b, c, imm);
        }
        let imm = if op.immediate_names_atom(b) { self.encoded_atom(imm) } else { imm };
        let mut record = [0u8; INSTRUCTION_BYTES];
        let fields = [op as u16, a, b, c];
        for (chunk, field) in record.as_chunks_mut::<{ size_of::<u16>() }>().0.iter_mut().zip(fields) {
            chunk.copy_from_slice(&field.to_le_bytes());
        }
        record[INSTRUCTION_FIELDS * size_of::<u16>()..].copy_from_slice(&imm.to_le_bytes());
        self.wire.raw(&record);
    }
    /// An instruction's LEB128 record, for a packed writer (`pack_unlowered`).
    pub(crate) fn packed_instruction(&mut self, op: Op, a: u16, b: u16, c: u16, imm: u32) {
        let imm = if op.immediate_names_atom(b) { self.encoded_atom(imm) } else { imm };
        for value in [op as u32, u32::from(a), u32::from(b), u32::from(c), imm] {
            self.leb(value);
        }
    }
    #[inline]
    pub(crate) fn u8(&mut self, value: u8) { self.wire.u8(value); }
    #[inline]
    pub(crate) fn bool(&mut self, value: bool) { self.wire.bool(value); }
    /// A source position table as it is coded in memory, and its final entry: decoding copies
    /// the bytes instead of coding each entry again (`BinaryReader::source_positions`).
    #[inline]
    pub(crate) fn source_positions(&mut self, table: &crate::bytecode::SourcePositions) {
        let (bytes, last) = table.encoded();
        self.u32(bytes.len() as u32);
        self.wire.raw(bytes);
        match last {
            Some(entry) => { self.u8(1); self.u32(entry.pc); self.u32(entry.offset); }
            None => self.u8(0),
        }
    }
    #[inline]
    pub(crate) fn u16(&mut self, value: u16) { if self.packed { self.leb(u32::from(value)) } else { self.wire.u16(value) } }
    #[inline]
    pub(crate) fn u32(&mut self, value: u32) { if self.packed { self.leb(value) } else { self.wire.u32(value) } }
    #[inline]
    pub(crate) fn string(&mut self, value: &str) { self.u32(value.len() as u32); self.wire.raw(value.as_bytes()); }
    #[inline]
    /// The program's own names: every name past the static prefix, which every build holds.
    pub(crate) fn strings(&mut self, values: &AtomTable) {
        self.u32((values.len() - STATIC_COUNT) as u32);
        for value in values.iter().skip(STATIC_COUNT) { self.string(value); }
    }
    /// A counted list, each item written by `write`: the mirror of `BinaryReader::list`.
    #[inline]
    pub(crate) fn list<T>(&mut self, items: &[T], mut write: impl FnMut(&mut Self, &T)) {
        self.u32(items.len() as u32);
        for item in items { write(self, item); }
    }
    #[inline]
    pub(crate) fn u16s(&mut self, values: &[u16]) { if self.packed { self.list(values, |out, value| out.u16(*value)); } else { self.wire.u16s(values); } }
    #[inline]
    pub(crate) fn option_u32(&mut self, value: Option<u32>) { self.u32(value.unwrap_or(u32::MAX)); }
}
