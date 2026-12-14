// The object extras record's layout: the words generated code reads of an object's `ExtrasRecord`
// (`heap::extras_arena`). ONE source for the layout. The runtime's record is const-checked against
// these offsets and size (`heap::extras_arena`), and the stencil crate mounts this file
// (`stencils/layout.rs`), so both builds read the same numbers. Only word-sized and `u32`/`u8`
// fields, `#[repr(C)]`, so the offsets are the same in both builds.
#![allow(dead_code)]

use super::object_encoding::INLINE_PROPERTY_COUNT;

/// The extras record as the stencils see it: the fields of `ExtrasRecord`, in its order, with each
/// `Value` as the word it is (`u64`). The runtime's `ExtrasRecord` must match it in size, alignment and
/// every offset below.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExtrasRecordWords {
    /// The object's inline property values.
    pub(crate) inline_properties: [u64; INLINE_PROPERTY_COUNT],
    /// An array's storage position.
    pub(crate) arena_start: u32,
    /// The object's indexed store, as an ElementRun id (`NO_PART` for none).
    pub(crate) elements: u32,
    /// What has been recorded about the object's properties (`ElementFacts`).
    pub(crate) element_facts: u8,
    /// Zeroed padding up to the record's alignment.
    pub(crate) pad: [u8; 3],
    /// The index of the record's rare extras (`NO_PART` for none).
    pub(crate) rare: u32,
}

/// The record's size and alignment, which the extras arena indexes by.
pub(crate) const RECORD_SIZE: usize = std::mem::size_of::<ExtrasRecordWords>();
pub(crate) const RECORD_ALIGN: usize = std::mem::align_of::<ExtrasRecordWords>();

/// Byte offsets of the record's fields: the single source the staged layouts and the stencils take.
pub(crate) const RECORD_INLINE_PROPERTIES_OFFSET: usize =
    std::mem::offset_of!(ExtrasRecordWords, inline_properties);
pub(crate) const RECORD_ARENA_START_OFFSET: usize = std::mem::offset_of!(ExtrasRecordWords, arena_start);
pub(crate) const RECORD_ELEMENTS_OFFSET: usize = std::mem::offset_of!(ExtrasRecordWords, elements);
pub(crate) const RECORD_ELEMENT_FACTS_OFFSET: usize =
    std::mem::offset_of!(ExtrasRecordWords, element_facts);
pub(crate) const RECORD_RARE_OFFSET: usize = std::mem::offset_of!(ExtrasRecordWords, rare);
