//! The native readers' views of the fixed record layouts: where an array, function, object or environment
//! record keeps the words generated code reads, each derived from the storage types themselves.
use super::{array_elements, cell, extras_arena, records, thin_slice};
use crate::staged::layout_offsets as L;
pub use crate::staged::layout_offsets::{
    NATIVE_ARRAY_LAYOUT, NATIVE_ENVIRONMENT_LAYOUT, NATIVE_FUNCTION_LAYOUT, NATIVE_OBJECT_LAYOUT,
    NATIVE_RECORD_CURSOR_LAYOUT,
};
use crate::value::Value;
use crate::value_vec::INLINE_PROPERTY_COUNT;

/// A Map or Set record (`CollectionRecord`): its ordinary object part at `object_offset`, whose
/// shape and prototype link a method read by name of it tests (`staged::elements::plain_collection_link`).
pub const NATIVE_COLLECTION_LAYOUT: crate::staged::elements::CollectionLayout =
    crate::staged::elements::CollectionLayout {
        record_size: cell::NATIVE_COLLECTION_RECORD_SIZE,
        object_offset: cell::NATIVE_COLLECTION_OBJECT_OFFSET,
    };

/// The native reader's view of an iterator record (`IteratorRecord`), as the array values step reads it
/// (`staged::iteration_steps::array_values_next`): its kind and done bytes, its source, and its
/// position, whose low half the step stores (a word no collector traces, past no barrier). The
/// offsets are the declaration's in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeIteratorLayout {
    pub record_size: usize,
    pub source_offset: usize,
    pub kind_offset: usize,
    pub done_offset: usize,
    pub index_offset: usize,
    pub position_high_offset: usize,
    /// The kinds below this one step an array's values (`IteratorKind::VALUES_KINDS`).
    pub values_kinds: u8,
}

pub const NATIVE_ITERATOR_LAYOUT: NativeIteratorLayout = {
    use cell::IteratorRecord as R;
    NativeIteratorLayout {
        record_size: std::mem::size_of::<R>(),
        source_offset: std::mem::offset_of!(R, source),
        kind_offset: std::mem::offset_of!(R, kind),
        done_offset: std::mem::offset_of!(R, done),
        index_offset: std::mem::offset_of!(R, index),
        position_high_offset: std::mem::offset_of!(R, ext.position_high),
        values_kinds: cell::IteratorKind::VALUES_KINDS,
    }
};

const _: () = assert!(
    std::mem::size_of::<records::RecordCursor>() == 8
        && std::mem::align_of::<records::RecordCursor>() == 4,
    "generated code reads a record cursor as two u32 words"
);

/// Which invariants an existing-slot store must preserve. Native views cannot
/// replace property storage; typed native regions also leave on content widening.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PropertyStoreLayout {
    Preserve,
    /// Native code leaves before a store that retires its content observations.
    PreserveNative,
    MayWiden,
}

/// The header of storage that holds no slot: marked sparse, so a dense read of it misses.
static ABSENT_ENVIRONMENT_HEADER: u64 = thin_slice::NATIVE_MARK_BIT;
/// The storage word that names that header, as an `EnvironmentSlots` names its own.
static ABSENT_ENVIRONMENT_STORAGE: &u64 = &ABSENT_ENVIRONMENT_HEADER;

/// The address of storage every native environment read misses at (`staged::environment::environment_slot`): the word
/// a payload holds where its running body has no environment window.
pub fn absent_environment_storage() -> u64 {
    std::ptr::from_ref(&ABSENT_ENVIRONMENT_STORAGE).addr() as u64
}

const _: () = assert!(
    NATIVE_OBJECT_LAYOUT
        .record_size
        .is_multiple_of(NATIVE_OBJECT_LAYOUT.record_align)
);
const _: () = assert!(NATIVE_OBJECT_LAYOUT.property_value_size == std::mem::size_of::<Value>());
const _: () = assert!(NATIVE_OBJECT_LAYOUT.property_value_align == std::mem::align_of::<Value>());
const _: () = assert!(NATIVE_OBJECT_LAYOUT.inline_property_count > 0);
const _: () =
    assert!(NATIVE_OBJECT_LAYOUT.storage_start_mask & NATIVE_OBJECT_LAYOUT.dictionary_mask == 0);

const _: () = assert!(
    NATIVE_ARRAY_LAYOUT
        .record_size
        .is_multiple_of(NATIVE_ARRAY_LAYOUT.record_align)
);

// The shared layout numbers (`staged::layout_offsets`) are this build's own.
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.record_capacity == records::OBJECT_RECORD_CAPACITY);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.record_size == cell::NATIVE_OBJECT_RECORD_SIZE);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.record_align == cell::NATIVE_OBJECT_RECORD_ALIGN);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.layout_offset == cell::NATIVE_OBJECT_LAYOUT_OFFSET);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.meta_offset == cell::NATIVE_OBJECT_META_OFFSET);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.auxiliary_offset == cell::NATIVE_OBJECT_AUXILIARY_OFFSET);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.payload_offset == cell::NATIVE_OBJECT_PAYLOAD_OFFSET);
const _: () = assert!(
    L::NATIVE_OBJECT_LAYOUT.extras_arena_start_offset
        == cell::NATIVE_OBJECT_EXTRAS_ARENA_START_OFFSET
);
const _: () = assert!(
    L::NATIVE_OBJECT_LAYOUT.extras_element_facts_offset
        == cell::NATIVE_OBJECT_EXTRAS_ELEMENT_FACTS_OFFSET
);
const _: () = assert!(
    L::NATIVE_OBJECT_LAYOUT.extras_inline_values_offset
        == cell::NATIVE_OBJECT_EXTRAS_INLINE_VALUES_OFFSET
);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.extras_record_size == extras_arena::RECORD_SIZE);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.extras_arena_start_offset == extras_arena::RECORD_ARENA_START_OFFSET);
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.extras_elements_offset == extras_arena::RECORD_ELEMENTS_OFFSET);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.inline_storage_mask == cell::NATIVE_OBJECT_INLINE_STORAGE_MASK);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.array_mask == cell::NATIVE_OBJECT_ARRAY_MASK);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.storage_start_mask == crate::value_vec::START_MASK);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.dictionary_mask == crate::value_vec::DICTIONARY_STORAGE);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.inline_form == cell::NATIVE_OBJECT_INLINE_FORM);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.extras_form == cell::NATIVE_OBJECT_EXTRAS_FORM);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.narrow_form == crate::value_vec::NARROW_FORM);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.narrow_run_tag == cell::NATIVE_OBJECT_NARROW_RUN_TAG);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.integrity_mask == crate::value_vec::VALUE_VEC_INTEGRITY_BITS);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.inline_property_count == INLINE_PROPERTY_COUNT);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.extras_tag == cell::NATIVE_OBJECT_EXTRAS_TAG);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.extras_tag_mask == cell::NATIVE_OBJECT_EXTRAS_TAG_MASK);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.proto_mask == cell::NATIVE_OBJECT_PROTO_MASK);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.proto_record_base == cell::NATIVE_OBJECT_PROTO_RECORD_BASE);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.proto_record_end == cell::NATIVE_OBJECT_PROTO_RECORD_END);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.mark_records_per_block == records::NATIVE_RECORDS_PER_BLOCK);
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.mark_word_bits == records::NATIVE_RECORD_MARK_WORD_BITS);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.mark_block_size == records::NATIVE_RECORD_BLOCK_SIZE);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.mark_offset == records::NATIVE_RECORD_MARK_OFFSET);
const _: () = assert!(L::NATIVE_OBJECT_LAYOUT.property_value_size == std::mem::size_of::<Value>());
const _: () =
    assert!(L::NATIVE_OBJECT_LAYOUT.property_value_align == std::mem::align_of::<Value>());
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.record_capacity == records::ARRAY_RECORD_CAPACITY);
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.record_size == cell::NATIVE_ARRAY_RECORD_SIZE);
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.record_align == cell::NATIVE_ARRAY_RECORD_ALIGN);
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.elements_offset == cell::NATIVE_ARRAY_ELEMENTS_OFFSET);
const _: () = assert!(
    L::NATIVE_ARRAY_LAYOUT.extras_elements_offset == cell::NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET
);
const _: () = assert!(
    L::NATIVE_ARRAY_LAYOUT.elements_header_offset == array_elements::NATIVE_HEADER_POINTER_OFFSET
);
const _: () = assert!(
    L::NATIVE_ARRAY_LAYOUT.header_length_offset == array_elements::NATIVE_HEADER_LENGTH_OFFSET
);
const _: () = assert!(
    L::NATIVE_ARRAY_LAYOUT.header_values_offset == array_elements::NATIVE_HEADER_VALUES_OFFSET
);
const _: () = assert!(
    L::NATIVE_ARRAY_LAYOUT.header_owners_offset == array_elements::NATIVE_HEADER_OWNERS_OFFSET
);
const _: () = assert!(
    L::NATIVE_ARRAY_LAYOUT.header_capacity_offset == array_elements::NATIVE_HEADER_CAPACITY_OFFSET
);
const _: () =
    assert!(L::NATIVE_ARRAY_LAYOUT.capacity_mask == array_elements::NATIVE_HEADER_CAPACITY_MASK);
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.object_offset == cell::NATIVE_ARRAY_OBJECT_OFFSET);
const _: () = assert!(L::NATIVE_ARRAY_LAYOUT.frozen_mask == crate::value_vec::VALUE_VEC_FROZEN);
const _: () =
    assert!(L::NATIVE_ARRAY_LAYOUT.integrity_mask == crate::value_vec::VALUE_VEC_INTEGRITY_BITS);
const _: () = assert!(
    L::NATIVE_RECORD_CURSOR_LAYOUT.next_offset == std::mem::offset_of!(records::RecordCursor, next)
);
const _: () = assert!(
    L::NATIVE_RECORD_CURSOR_LAYOUT.limit_offset
        == std::mem::offset_of!(records::RecordCursor, limit)
);
const _: () = assert!(L::NATIVE_ENVIRONMENT_LAYOUT.header_pointer_offset == 0);
const _: () = assert!(L::NATIVE_ENVIRONMENT_LAYOUT.sparse_mark == thin_slice::NATIVE_MARK_BIT);
const _: () = assert!(
    L::NATIVE_ENVIRONMENT_LAYOUT.slots_offset == thin_slice::NATIVE_WORD_ELEMENTS_OFFSET as u64
);
const _: () =
    assert!(L::NATIVE_ENVIRONMENT_LAYOUT.slot_size == std::mem::size_of::<Value>() as u64);
const _: () = assert!(L::NATIVE_FUNCTION_LAYOUT.record_size == cell::NATIVE_FUNCTION_RECORD_SIZE);
const _: () =
    assert!(L::NATIVE_FUNCTION_LAYOUT.object_offset == cell::NATIVE_FUNCTION_OBJECT_OFFSET);
