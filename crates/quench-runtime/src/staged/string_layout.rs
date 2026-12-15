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
pub(crate) const KIND_ASCII: u8 = 0;
pub(crate) const KIND_LATIN1: u8 = 1;
pub(crate) const KIND_WIDE: u8 = 2;
pub(crate) const KIND_ROPE: u8 = 3;
pub(crate) const KIND_PARTS: u8 = 4;

/// The run a text names when it has none: an empty text, a rope, and parts.
pub(crate) const NO_RUN: u32 = 0;

/// A string's text as its record holds it: the kind, the length in units, the run's id in its
/// arena (`NO_RUN` for none), and a rope's two halves. A flat kind names its run and has no halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub(crate) struct StringText {
    pub(crate) kind: u8,
    /// Zeroed: explicit, so the struct has no implicit padding bytes.
    pub(crate) pad: [u8; 3],
    pub(crate) len: u32,
    pub(crate) run: u32,
    pub(crate) left: u32,
    pub(crate) right: u32,
}

impl StringText {
    /// The text of a flat run of `len` units of `kind` at `run`.
    pub(crate) const fn flat(kind: u8, len: u32, run: u32) -> Self {
        Self { kind, pad: [0; 3], len, run, left: NO_RUN, right: NO_RUN }
    }

    /// The text of a rope of `len` units whose halves are the string records `left` and `right`.
    pub(crate) const fn rope(len: u32, left: u32, right: u32) -> Self {
        Self { kind: KIND_ROPE, pad: [0; 3], len, run: NO_RUN, left, right }
    }

    pub(crate) const fn is_rope(self) -> bool {
        self.kind == KIND_ROPE
    }
}

/// One string record: its text, then whether every unit is ASCII (`1` or `0`, a byte any pattern
/// may hold), then explicit zeroed padding. Plain data, 24 bytes, no implicit padding.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct StringRecordHead {
    pub(crate) text: StringText,
    pub(crate) ascii: u8,
    /// Zeroed: explicit, so the record has no implicit padding bytes.
    pub(crate) pad: [u8; 3],
}

/// The stride of a string record.
pub(crate) const STRING_RECORD_SIZE: usize = size_of::<StringRecordHead>();
/// The text is 20 bytes; the ASCII byte follows it, and the padding fills the record to 24 bytes.
const _: () = assert!(size_of::<StringText>() == 20);
const _: () = assert!(offset_of!(StringRecordHead, ascii) == size_of::<StringText>());
const _: () = assert!(STRING_RECORD_SIZE == 24);

/// Where a record keeps its text's kind, length and run, and its ASCII flag.
pub(crate) const STRING_KIND_OFFSET: i32 =
    (offset_of!(StringRecordHead, text) + offset_of!(StringText, kind)) as i32;
pub(crate) const STRING_LEN_OFFSET: i32 =
    (offset_of!(StringRecordHead, text) + offset_of!(StringText, len)) as i32;
pub(crate) const STRING_RUN_OFFSET: i32 =
    (offset_of!(StringRecordHead, text) + offset_of!(StringText, run)) as i32;
pub(crate) const STRING_ASCII_OFFSET: i32 = offset_of!(StringRecordHead, ascii) as i32;

/// The bytes of one Latin-1 unit, and of one wide unit: the stride of each arena's runs.
pub(crate) const STRING_LATIN1_UNIT_BYTES: u64 = size_of::<u8>() as u64;
pub(crate) const STRING_WIDE_UNIT_BYTES: u64 = size_of::<u16>() as u64;

/// The bases native code addresses the unit arenas by: the Latin-1 and wide arenas (`heap::string_arena`).
/// The record range is the `StringRecords` family's (`Table::StringRecords`), resolved by id. Each is a
/// word, so a stencil holds them in its payload and the interpreter in its call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct StringBases<W> {
    pub latin1: W,
    pub wide: W,
}
