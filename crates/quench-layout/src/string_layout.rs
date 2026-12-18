// The string record and its text, as native code reads them: the ONE source of the string layout
// constants. The runtime mounts this file (`staged::string_layout`, which `heap::string_record` and
// `heap::string_arena` name their types from), and the stencil crate mounts it by path
// (`stencils/layout.rs`), so a stencil and the runtime derive every offset from these same
// `#[repr(C)]` types with `core::mem::offset_of!`. Only `core` items and plain integers here, so
// either crate compiles it.
//
// A flat string's units live in a run of a string arena (`heap::string_arena`): the run's id is the
// text's `run`, and its address is the arena's base plus the id times the unit size. The bases
// reach native code as `StringBases`, through `JsStepHead` for the stencils.
#![allow(dead_code)]

use core::mem::{offset_of, size_of};

/// The kinds of a `StringText`: ASCII bytes, Latin-1 bytes and wide units, each flat text in its
/// arena; a rope, whose halves are string record ids; and parts, whose parts are in the side table
/// (`heap::string_parts`) until a read writes them out. The flat kinds are the first three.
pub const KIND_ASCII: u8 = 0;
pub const KIND_LATIN1: u8 = 1;
pub const KIND_WIDE: u8 = 2;
pub const KIND_ROPE: u8 = 3;
pub const KIND_PARTS: u8 = 4;

/// The run a text names when it has none: an empty text, a rope, and parts.
pub const NO_RUN: u32 = 0;

/// The shortest slice, in units, that is a view of its owner's run rather than a copy.
pub const STRING_VIEW_MIN_UNITS: u32 = 64;

/// Explicit padding bytes trailing `StringText::kind` and `StringRecordHead::ascii`.
pub const STRING_PAD_BYTES: usize = 3;
const ZERO_PAD: [u8; STRING_PAD_BYTES] = [0; STRING_PAD_BYTES];

/// A string's text as its record holds it: the kind, the length in units, the run's id in its
/// arena (`NO_RUN` for none), and a rope's two halves. A flat kind names its run and has no halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct StringText {
    pub kind: u8,
    /// Zeroed: explicit, so the struct has no implicit padding bytes.
    pub pad: [u8; STRING_PAD_BYTES],
    pub len: u32,
    pub run: u32,
    pub left: u32,
    pub right: u32,
}

impl StringText {
    /// The text of a flat run of `len` units of `kind` at `run`, which owns the run.
    pub const fn flat(kind: u8, len: u32, run: u32) -> Self {
        Self { kind, pad: ZERO_PAD, len, run, left: NO_RUN, right: NO_RUN }
    }

    /// The text of a view of `len` units of `kind` at `run`, a sub-range of the run owned by the
    /// string record `owner`. A view names its owner in `left`, so `left != NO_RUN` marks it.
    pub const fn view(kind: u8, len: u32, run: u32, owner: u32) -> Self {
        Self { kind, pad: ZERO_PAD, len, run, left: owner, right: NO_RUN }
    }

    /// The text of a rope of `len` units whose halves are the string records `left` and `right`.
    pub const fn rope(len: u32, left: u32, right: u32) -> Self {
        Self { kind: KIND_ROPE, pad: ZERO_PAD, len, run: NO_RUN, left, right }
    }

    /// The placeholder text of an unwritten string of parts whose `Parts` live at slab index `slot`.
    pub const fn parts(slot: u32) -> Self {
        Self { kind: KIND_PARTS, pad: ZERO_PAD, len: 0, run: NO_RUN, left: slot, right: NO_RUN }
    }

    pub const fn is_rope(self) -> bool {
        self.kind == KIND_ROPE
    }
}

/// One string record: its text, then whether every unit is ASCII (`1` or `0`, a byte any pattern
/// may hold), then explicit zeroed padding. Plain data, 24 bytes, no implicit padding.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct StringRecordHead {
    pub text: StringText,
    pub ascii: u8,
    /// Zeroed: explicit, so the record has no implicit padding bytes.
    pub pad: [u8; STRING_PAD_BYTES],
}

/// The stride of a string record.
pub const STRING_RECORD_SIZE: usize = size_of::<StringRecordHead>();
/// The text is 20 bytes; the ASCII byte follows it, and the padding fills the record to 24 bytes.
const _: () = assert!(size_of::<StringText>() == 20);
const _: () = assert!(offset_of!(StringRecordHead, ascii) == size_of::<StringText>());
const _: () = assert!(STRING_RECORD_SIZE == 24);

/// Where a record keeps its text's kind, length and run, and its ASCII flag.
pub const STRING_KIND_OFFSET: i32 =
    (offset_of!(StringRecordHead, text) + offset_of!(StringText, kind)) as i32;
pub const STRING_LEN_OFFSET: i32 =
    (offset_of!(StringRecordHead, text) + offset_of!(StringText, len)) as i32;
pub const STRING_RUN_OFFSET: i32 =
    (offset_of!(StringRecordHead, text) + offset_of!(StringText, run)) as i32;

/// The bytes of one Latin-1 unit, and of one wide unit: the stride of each arena's runs.
pub const STRING_LATIN1_UNIT_BYTES: u64 = size_of::<u8>() as u64;
pub const STRING_WIDE_UNIT_BYTES: u64 = size_of::<u16>() as u64;

impl StringRecordHead {
    /// The record of the flat text `text`, ASCII when `ascii` says so.
    pub const fn flat(text: StringText, ascii: bool) -> Self {
        Self { text, ascii: ascii as u8, pad: ZERO_PAD }
    }

    /// The record of a rope of `len` units whose halves are the records `left` and `right`.
    pub const fn rope(len: u32, left: u32, right: u32, ascii: bool) -> Self {
        Self::flat(StringText::rope(len, left, right), ascii)
    }

    /// The record of the string of parts, unwritten: its parts sit in a `Slab<Parts>` at slot
    /// index `slot`, and its flat text replaces it on first read.
    pub const fn parts(slot: u32) -> Self {
        Self::flat(StringText::parts(slot), false)
    }

    /// The text the record names (a placeholder for parts).
    pub const fn text(&self) -> StringText {
        self.text
    }

    /// Whether the record holds a string of parts, which its first read writes out.
    pub fn is_parts(&self) -> bool {
        self.text.kind == KIND_PARTS
    }

    /// The `Slab<Parts>` slot of an unwritten string of parts.
    pub const fn parts_slot(&self) -> Option<u32> {
        if self.text.kind == KIND_PARTS {
            Some(self.text.left)
        } else {
            None
        }
    }

    /// Whether the record holds a rope, which flattens on its first flat read.
    pub fn is_rope(&self) -> bool {
        self.text.kind == KIND_ROPE
    }

    /// The halves of a rope: the record ids of its left and right parts.
    pub fn rope_halves(&self) -> Option<(u32, u32)> {
        self.is_rope().then_some((self.text.left, self.text.right))
    }

    /// Whether the record holds flat text: no parts or rope to write out or flatten.
    pub fn is_flat(&self) -> bool {
        matches!(self.text.kind, KIND_ASCII | KIND_LATIN1 | KIND_WIDE)
    }

    /// The owner of a view: the string record whose run this flat text is a sub-range of. `None`
    /// for a record that owns its run, and for every record that is not flat text.
    pub fn view_owner(&self) -> Option<u32> {
        if self.is_flat() && self.text.left != NO_RUN {
            Some(self.text.left)
        } else {
            None
        }
    }

    /// The string's length in units.
    pub fn len(&self) -> usize {
        self.text.len as usize
    }

    /// Whether the string has no units.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether every unit is ASCII.
    pub fn ascii(&self) -> bool {
        self.ascii != 0
    }

    /// Bytes of flat units the record's text holds, which its payload is charged for. A rope, a
    /// string of parts, and a view (whose owner holds its units) hold none of their own.
    pub fn payload_bytes(&self) -> usize {
        if self.view_owner().is_some() {
            return 0;
        }
        match self.text.kind {
            KIND_ASCII | KIND_LATIN1 => self.len(),
            KIND_WIDE => self.len() * size_of::<u16>(),
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_PARTS_SLOT: u32 = 42;

    #[test]
    fn parts_record_encodes_and_reads_slab_slot() {
        let record = StringRecordHead::parts(TEST_PARTS_SLOT);
        assert!(record.is_parts());
        assert_eq!(record.parts_slot(), Some(TEST_PARTS_SLOT));
        assert!(!record.is_flat());
        assert!(!record.is_rope());
        assert_eq!(record.rope_halves(), None);
        assert_eq!(record.text().run, NO_RUN);
        assert_eq!(record.payload_bytes(), 0);
    }

    #[test]
    fn view_names_owner_and_owns_no_units() {
        const VIEW_OWNER: u32 = 7;
        const VIEW_RUN: u32 = 9;
        const VIEW_LEN: u32 = 100;
        let text = StringText::view(KIND_ASCII, VIEW_LEN, VIEW_RUN, VIEW_OWNER);
        assert_eq!(text.kind, KIND_ASCII);
        assert_eq!(text.len, VIEW_LEN);
        assert_eq!(text.run, VIEW_RUN);
        assert_eq!(text.left, VIEW_OWNER);
        assert_eq!(text.right, NO_RUN);
        let record = StringRecordHead::flat(text, true);
        assert!(record.is_flat());
        assert_eq!(record.view_owner(), Some(VIEW_OWNER));
        assert_eq!(record.payload_bytes(), 0);
    }

    #[test]
    fn owning_flat_record_has_no_view_owner() {
        let record = StringRecordHead::flat(StringText::flat(KIND_ASCII, 5, 3), true);
        assert_eq!(record.view_owner(), None);
        assert_eq!(record.payload_bytes(), 5);
        let rope = StringRecordHead::rope(5, 1, 2, true);
        assert_eq!(rope.view_owner(), None);
    }
}
