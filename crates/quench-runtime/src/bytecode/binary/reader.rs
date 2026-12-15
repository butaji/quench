//! The decoder's byte source: bounded reads of integers, atoms and lists, which name the
//! reader's atom ids for an encoding that is not the program's own.

use super::*;
use quench_layout::leb128;

/// A field site's source word, read as its optional offset (`FieldSite::sources`): an offset
/// of `FieldSite::NO_SOURCE` names no source, so an encoding that stores one is invalid.
#[inline]
pub(crate) fn field_source_word(input: &mut BinaryReader<'_>) -> Result<u32, String> {
    match input.optional_source_offset()? {
        None => Ok(FieldSite::NO_SOURCE),
        Some(FieldSite::NO_SOURCE) => Err("invalid field site".into()),
        Some(offset) => Ok(offset),
    }
}

pub(crate) struct BinaryReader<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) cursor: usize,
    /// A compact encoding's atom ids, by table position; none when ids are the program's.
    pub(crate) atoms: Option<std::rc::Rc<[u32]>>,
    /// LEB128 integers (`BinaryWriter::packed`).
    pub(crate) packed: bool,
    /// An unlowered record, without a lowered one's memos (`BinaryWriter::unlowered`).
    pub(crate) unlowered: bool,
}

#[rustfmt::skip]
impl<'a> BinaryReader<'a> {
    #[inline]
    pub(crate) fn new(bytes: &'a [u8]) -> Self { Self { bytes, cursor: 0, atoms: None, packed: false, unlowered: false } }
    /// A reader of `bytes`, a part of this reader's input, under the same atom ids.
    #[inline]
    pub(crate) fn sub_reader<'b>(&self, bytes: &'b [u8]) -> BinaryReader<'b> { BinaryReader { bytes, cursor: 0, atoms: self.atoms.clone(), packed: self.packed, unlowered: self.unlowered } }
    /// A one-byte boolean, named by `what` in its error.
    #[inline]
    pub(crate) fn flag(&mut self, what: &str) -> Result<bool, String> {
        match self.u8()? { 0 => Ok(false), 1 => Ok(true), _ => Err(format!("invalid residual {what} flag")) }
    }
    /// A function's dispatch class, written as its discriminant.
    #[inline]
    pub(crate) fn dispatch_class(&mut self) -> Result<DispatchClass, String> {
        match self.u8()? {
            byte if byte == DispatchClass::General as u8 => Ok(DispatchClass::General),
            byte if byte == DispatchClass::Numeric as u8 => Ok(DispatchClass::Numeric),
            _ => Err("invalid residual dispatch class".into()),
        }
    }
    pub(crate) fn source_positions(&mut self) -> Result<crate::bytecode::SourcePositions, String> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?.to_vec();
        let last = match self.u8()? {
            0 => None,
            1 => Some(SourceOffset { pc: self.u32()?, offset: self.u32()? }),
            _ => return Err("invalid residual source position table".into()),
        };
        Ok(crate::bytecode::SourcePositions::from_encoded(bytes, last))
    }
    #[inline]
    pub(crate) fn atom(&mut self) -> Result<Atom, String> {
        let encoded = self.u32()?;
        Ok(Atom::from_raw(self.atom_id(encoded)?))
    }
    /// The reader's id for the atom `encoded` names (`BinaryWriter::atom`).
    #[inline]
    pub(crate) fn atom_id(&self, encoded: u32) -> Result<u32, String> {
        match &self.atoms {
            None => Ok(encoded),
            Some(ids) => ids.get(encoded as usize).copied().ok_or_else(|| "residual atom outside its table".into()),
        }
    }
    /// One instruction's record (`BinaryWriter::instruction`), read whole: its opcode, fields
    /// and immediate, which is the reader's atom id when it names an atom. Reading the record
    /// field by field checked its bounds five times.
    pub(crate) fn instruction(&mut self) -> Result<(Op, u16, u16, u16, u32), String> {
        if self.packed {
            let op = Op::from_index(usize::from(self.u16()?)).ok_or_else(|| String::from("invalid residual opcode"))?;
            let (a, b, c) = (self.u16()?, self.u16()?, self.u16()?);
            let encoded = self.u32()?;
            let imm = if op.immediate_names_atom(b) { self.atom_id(encoded)? } else { encoded };
            return Ok((op, a, b, c, imm));
        }
        const FIELD: usize = size_of::<u16>();
        let record = self.array::<INSTRUCTION_BYTES>()?;
        let field = |index: usize| u16::from_le_bytes([record[index * FIELD], record[index * FIELD + 1]]);
        let [op, a, b, c] = std::array::from_fn::<u16, INSTRUCTION_FIELDS, _>(field);
        let op = Op::from_index(usize::from(op)).ok_or_else(|| String::from("invalid residual opcode"))?;
        let encoded = u32::from_le_bytes(record[INSTRUCTION_FIELDS * FIELD..].try_into().expect("a record ends in its immediate"));
        let imm = if op.immediate_names_atom(b) { self.atom_id(encoded)? } else { encoded };
        Ok((op, a, b, c, imm))
    }
    #[inline]
    pub(crate) fn option_atom(&mut self) -> Result<Option<Atom>, String> {
        let encoded = self.u32()?;
        if encoded == u32::MAX { return Ok(None); }
        Ok(Some(Atom::from_raw(self.atom_id(encoded)?)))
    }
    #[inline]
    pub(crate) fn atom_pair(&mut self) -> Result<(Atom, u16), String> { Ok((self.atom()?, self.u16()?)) }
    /// Bindings are kept sorted by atom (`NameBindings`, `BindingSite`); ids a compact
    /// encoding maps to its reader's VM keep no order, so they are sorted again.
    #[inline]
    pub(crate) fn restore_atom_order(&self, bindings: &mut [EvalBinding]) {
        if self.atoms.is_some() { EvalBinding::sort_by_atom(bindings); }
    }
    /// A presence tag, then the payload `read` decodes when it is set; any other tag is `error`.
    #[inline]
    pub(crate) fn tagged<T>(
        &mut self,
        error: &str,
        read: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(read(self)?)),
            _ => Err(error.into()),
        }
    }
    #[inline]
    pub(crate) fn optional_atom_pair(&mut self) -> Result<Option<(Atom, u16)>, String> {
        self.tagged("invalid residual option", Self::atom_pair)
    }
    /// The immediate of an instruction of `op` with field `b`, an atom when it names one.
    #[inline]
    pub(crate) fn immediate(&mut self, op: Op, b: u16) -> Result<u32, String> {
        if op.immediate_names_atom(b) { Ok(self.atom()?.raw()) } else { self.u32() }
    }
    #[inline]
    pub(crate) fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self.cursor.checked_add(len).ok_or("residual overflow")?;
        let value = self.bytes.get(self.cursor..end).ok_or("truncated residual")?;
        self.cursor = end;
        Ok(value)
    }
    #[inline]
    pub(crate) fn magic(&mut self, value: &[u8]) -> Result<(), String> {
        if self.take(value.len())? == value { Ok(()) } else { Err("invalid residual header".into()) }
    }
    /// The next `N` bytes, read without a call; a truncated residual reports through `take`.
    #[inline(always)]
    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        if let Some(bytes) = self.bytes.get(self.cursor..).and_then(<[u8]>::first_chunk::<N>) {
            self.cursor += N;
            return Ok(*bytes);
        }
        self.take(N).map(|bytes| bytes.try_into().expect("take returns N bytes"))
    }
    #[inline]
    pub(crate) fn u8(&mut self) -> Result<u8, String> { Ok(self.array::<1>()?[0]) }
    #[inline]
    pub(crate) fn bool(&mut self) -> Result<bool, String> {
        match self.u8()? {
            value if value == u8::from(false) => Ok(false),
            value if value == u8::from(true) => Ok(true),
            _ => Err("invalid residual boolean".into()),
        }
    }
    #[inline]
    pub(crate) fn u16(&mut self) -> Result<u16, String> {
        if self.packed { return u16::try_from(self.leb()?).map_err(|_| String::from("invalid packed u16")); }
        Ok(u16::from_le_bytes(self.array()?))
    }
    #[inline]
    pub(crate) fn u32(&mut self) -> Result<u32, String> { if self.packed { self.leb() } else { Ok(u32::from_le_bytes(self.array()?)) } }
    #[inline(always)]
    pub(crate) fn leb(&mut self) -> Result<u32, String> {
        if let Some(&byte) = self.bytes.get(self.cursor) && byte < leb128::CONTINUATION {
            self.cursor += 1;
            return Ok(u32::from(byte));
        }
        self.leb_long()
    }
    #[inline]
    pub(crate) fn leb_long(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for shift in (0..PACKED_MAX_BITS).step_by(leb128::PAYLOAD_BITS as usize) {
            let byte = self.u8()?;
            value |= u32::from(byte & leb128::PAYLOAD_MASK) << shift;
            if byte & leb128::CONTINUATION == 0 { return Ok(value); }
        }
        Err("invalid packed integer".into())
    }
    #[inline]
    pub(crate) fn u64(&mut self) -> Result<u64, String> { Ok(u64::from_le_bytes(self.array()?)) }
    #[inline]
    pub(crate) fn string(&mut self) -> Result<String, String> {
        self.str_ref().map(str::to_owned)
    }
    /// The next string, borrowed from the encoding.
    #[inline]
    pub(crate) fn str_ref(&mut self) -> Result<&'a str, String> {
        let len = self.u32()? as usize;
        std::str::from_utf8(self.take(len)?).map_err(|_| "invalid residual string".into())
    }
    pub(crate) fn strings(&mut self) -> Result<AtomTable, String> {
        let count = self.u32()? as usize;
        let mut text = String::new();
        let mut ends = Vec::with_capacity(count);
        for _ in 0..count {
            let len = self.u32()? as usize;
            let value = std::str::from_utf8(self.take(len)?).map_err(|_| "invalid residual string")?;
            text.push_str(value);
            ends.push(text.len() as u32);
        }
        Ok(AtomTable::new(text, ends))
    }
    #[inline]
    pub(crate) fn u16s(&mut self) -> Result<Vec<u16>, String> { self.list(|input| input.u16()) }
    #[inline]
    pub(crate) fn option_u32(&mut self) -> Result<Option<u32>, String> {
        let value = self.u32()?;
        Ok((value != u32::MAX).then_some(value))
    }
    #[inline]
    pub(crate) fn optional_source_offset(&mut self) -> Result<Option<u32>, String> {
        self.tagged("invalid residual source option", Self::u32)
    }
    /// A counted list, allocated at its exact length: collecting through `Result` would
    /// lose the count and leave each list with doubling slack. Every element takes at least
    /// a byte, which bounds the allocation a corrupt count can ask for.
    #[inline]
    pub(crate) fn list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Result<T, String>) -> Result<Vec<T>, String> {
        let len = self.u32()? as usize;
        let mut values = Vec::with_capacity(len.min(self.bytes.len() - self.cursor));
        for _ in 0..len {
            values.push(read(self)?);
        }
        Ok(values)
    }
    #[inline]
    pub(crate) fn finish(self) -> Result<(), String> {
        if self.cursor == self.bytes.len() { Ok(()) } else { Err("trailing residual data".into()) }
    }
}
