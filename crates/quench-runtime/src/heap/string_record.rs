//! String records. A flat string's record holds its text as a `StringText` (its run in the string
//! arenas, `string_arena`), and a rope's record holds its two halves' record ids instead. A string
//! of parts holds the kind `KIND_PARTS`, and its `Parts` sit in the side table (`string_parts`)
//! until a first read writes them out. The record is the layout native code reads
//! (`staged::string_layout`): 24 bytes, with the ASCII flag beside the text.
use crate::snapshot::{Reader, SnapshotResult, Writer};
use crate::staged::string_layout::{
    KIND_ASCII, KIND_LATIN1, KIND_PARTS, KIND_ROPE, KIND_WIDE, NO_RUN, StringText,
};

pub(crate) use crate::staged::string_layout::StringRecordHead as StringRecord;

impl StringRecord {
    /// The record of the flat text `text`, ASCII when `ascii` says so.
    pub(crate) const fn flat(text: StringText, ascii: bool) -> Self {
        Self { text, ascii }
    }

    /// The record of a rope of `len` units whose halves are the records `left` and `right`.
    pub(crate) const fn rope(len: u32, left: u32, right: u32, ascii: bool) -> Self {
        Self::flat(StringText::rope(len, left, right), ascii)
    }

    /// The record of the string of parts, unwritten: its parts are in the side table, and its
    /// text is set by its first read.
    pub(crate) const fn parts() -> Self {
        Self::flat(StringText::flat(KIND_PARTS, 0, NO_RUN), false)
    }

    /// The text the record names (a placeholder for parts).
    pub(crate) const fn text(&self) -> StringText {
        self.text
    }

    /// Whether the record holds a string of parts, which its first read writes out.
    pub(crate) fn is_parts(&self) -> bool {
        self.text.kind == KIND_PARTS
    }

    /// Whether the record holds a rope, which flattens on its first flat read.
    pub(crate) fn is_rope(&self) -> bool {
        self.text.kind == KIND_ROPE
    }

    /// The halves of a rope: the record ids of its left and right parts.
    pub(crate) fn rope_halves(&self) -> Option<(u32, u32)> {
        self.is_rope().then_some((self.text.left, self.text.right))
    }

    /// Whether the record holds flat text: no parts or rope to write out or flatten.
    pub(crate) fn is_flat(&self) -> bool {
        matches!(self.text.kind, KIND_ASCII | KIND_LATIN1 | KIND_WIDE)
    }

    /// The string's length in units.
    pub(crate) fn len(&self) -> usize {
        self.text.len as usize
    }

    /// Whether every unit is ASCII.
    pub(crate) fn ascii(&self) -> bool {
        self.ascii
    }

    /// Bytes of flat units the record's text holds, which its payload is charged for. A rope or
    /// a string of parts holds none of its own.
    pub(crate) fn payload_bytes(&self) -> usize {
        match self.text.kind {
            KIND_ASCII | KIND_LATIN1 => self.len(),
            KIND_WIDE => self.len() * size_of::<u16>(),
            _ => 0,
        }
    }

    /// Writes the record as a snapshot keeps it: its text's words and its ASCII flag. The runs of
    /// the text are in the string arenas' sections. A snapshot writes parts out first.
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) {
        debug_assert!(!self.is_parts(), "a snapshot writes its parts out first");
        writer.u8(self.text.kind);
        writer.u32(self.text.len);
        writer.u32(self.text.run);
        writer.u32(self.text.left);
        writer.u32(self.text.right);
        writer.bool(self.ascii);
    }

    /// The record a snapshot wrote (`write_snapshot`).
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let text = StringText {
            kind: reader.u8()?,
            len: reader.u32()?,
            run: reader.u32()?,
            left: reader.u32()?,
            right: reader.u32()?,
        };
        let ascii = reader.bool()?;
        Ok(Self::flat(text, ascii))
    }
}
