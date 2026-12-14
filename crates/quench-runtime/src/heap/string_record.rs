//! String records. A flat string's record holds its text as a `StringText` (its run in the string
//! arenas, `string_arena`), and a rope's record holds its two halves' record ids instead. A
//! string of parts holds its `Parts` until its first read writes them out (`string_parts`). The
//! record also keeps the fields the hot paths read beside the text, so no arena read is needed for
//! them.
use super::side_arena::NO_PART;
use super::string_arena::{KIND_ASCII, KIND_LATIN1, KIND_WIDE, StringText};
use crate::snapshot::{Reader, SnapshotResult, Writer};
use crate::vm::wtf16::Parts;

/// One string record. Plain data: no `Drop`, and no `Rc` a sweep must drop off the heap's thread.
#[derive(Clone, Copy)]
pub(crate) struct StringRecord {
    /// The text: a flat run in the string arenas, or a rope's halves. Its `len` is the string's
    /// length in units; a string of parts holds a placeholder until it is written out.
    text: StringText,
    /// The parts of a string not yet written out (`string_parts`); `None` once it holds text.
    parts: Option<Parts>,
    /// Every unit is ASCII. Kept for a rope, whose text is in its halves, and for a flat run.
    ascii: bool,
    /// The low half of the units' text hash, made nonzero, once an equality compare computed it;
    /// zero before. Nothing writes it yet (step 3 candidate).
    compare_hash: u16,
}

impl StringRecord {
    /// The record of the flat text `text`, ASCII when `ascii` says so.
    pub(crate) const fn flat(text: StringText, ascii: bool) -> Self {
        Self { text, parts: None, ascii, compare_hash: 0 }
    }

    /// The record of a rope of `len` units whose halves are the records `left` and `right`.
    pub(crate) const fn rope(len: u32, left: u32, right: u32, ascii: bool) -> Self {
        Self::flat(StringText::rope(len, left, right), ascii)
    }

    /// The record of the string of `parts`, unwritten: its text is set by its first read.
    pub(crate) const fn parts(parts: Parts) -> Self {
        Self {
            text: StringText::flat(KIND_ASCII, 0, NO_PART),
            parts: Some(parts),
            ascii: false,
            compare_hash: 0,
        }
    }

    /// The text the record names (a placeholder for parts, which `parts` answers first).
    pub(crate) const fn text(&self) -> StringText {
        self.text
    }

    /// The parts of a string not yet written out.
    pub(crate) fn parts_held(&self) -> Option<&Parts> {
        self.parts.as_ref()
    }

    /// Whether the record holds a rope, which flattens on its first flat read.
    pub(crate) fn is_rope(&self) -> bool {
        self.parts.is_none() && self.text.is_rope()
    }

    /// The halves of a rope: the record ids of its left and right parts.
    pub(crate) fn rope_halves(&self) -> Option<(u32, u32)> {
        self.is_rope().then_some((self.text.left, self.text.right))
    }

    /// Whether the record holds flat text, with no parts or rope to write out or flatten.
    pub(crate) fn is_flat(&self) -> bool {
        self.parts.is_none() && !self.text.is_rope()
    }

    /// The string's length in units.
    pub(crate) fn len(&self) -> usize {
        self.text.len as usize
    }

    /// Whether every unit is ASCII.
    pub(crate) fn ascii(&self) -> bool {
        self.ascii
    }

    /// Calls `each` with the record ids the record holds: its parts' text ids, or a rope's halves.
    #[inline(always)]
    pub(crate) fn for_each_held(&self, mut each: impl FnMut(u32)) {
        if let Some(parts) = &self.parts {
            parts.for_each_text(each);
        } else if self.text.is_rope() {
            each(self.text.left);
            each(self.text.right);
        }
    }

    /// Bytes of flat units the record's text holds, which its payload is charged for. A rope or
    /// a string of parts holds none of its own.
    pub(crate) fn payload_bytes(&self) -> usize {
        if !self.is_flat() {
            return 0;
        }
        match self.text.kind {
            KIND_ASCII | KIND_LATIN1 => self.len(),
            KIND_WIDE => self.len() * size_of::<u16>(),
            _ => 0,
        }
    }

    /// Writes the record as a snapshot keeps it: its text's words and its ASCII flag. The runs of
    /// the text are in the string arenas' sections. A snapshot writes parts out first.
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) {
        debug_assert!(self.parts.is_none(), "a snapshot writes its parts out first");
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
