//! Layout-test helpers for the cell records: the native layouts the stencils and the runtime agree on.

use super::*;
use crate::heap::extras_arena::{
    RECORD_ARENA_START_OFFSET, RECORD_ELEMENT_FACTS_OFFSET, RECORD_ELEMENTS_OFFSET,
    RECORD_INLINE_PROPERTIES_OFFSET, RECORD_SIZE,
};

/// Every heap slot stores an `Option<Cell>`: a tag word and a payload of at most three
/// words. No variant may grow past that; an array record is smaller.
const MAX_CELL_BYTES: usize = 32;

#[test]
fn cells_stay_compact() {
    assert!(std::mem::size_of::<Option<Cell>>() <= MAX_CELL_BYTES);
    assert!(std::mem::size_of::<ArrayObject>() + std::mem::size_of::<Value>() <= MAX_CELL_BYTES);
}

#[test]
fn native_array_layout_is_derived_from_the_current_storage_types() {
    assert_eq!(NATIVE_ARRAY_RECORD_SIZE, std::mem::size_of::<ArrayObject>());
    assert_eq!(
        NATIVE_ARRAY_RECORD_ALIGN,
        std::mem::align_of::<ArrayObject>()
    );
    assert_eq!(
        NATIVE_ARRAY_ELEMENTS_OFFSET,
        std::mem::offset_of!(ArrayObject, object)
            + std::mem::offset_of!(Object, head)
            + std::mem::offset_of!(ObjectHead, payload)
    );
    assert_eq!(NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET, RECORD_ELEMENTS_OFFSET);
    assert_eq!(
        RECORD_ELEMENTS_OFFSET,
        crate::staged::object_extras::RECORD_ELEMENTS_OFFSET
    );
    let layout = super::super::NATIVE_ARRAY_LAYOUT;
    assert_eq!(
        layout.extras_elements_offset,
        NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET
    );
    assert_eq!(layout.record_size, std::mem::size_of::<ArrayObject>());
    assert_eq!(layout.record_align, std::mem::align_of::<ArrayObject>());
    assert_eq!(layout.elements_offset, NATIVE_ARRAY_ELEMENTS_OFFSET);
}

#[test]
fn native_object_offsets_are_derived_from_the_current_storage_types() {
    assert_eq!(NATIVE_OBJECT_RECORD_SIZE, std::mem::size_of::<Object>());
    assert_eq!(NATIVE_OBJECT_RECORD_ALIGN, std::mem::align_of::<Object>());
    assert_eq!(
        NATIVE_OBJECT_LAYOUT_OFFSET,
        std::mem::offset_of!(Object, head) + std::mem::offset_of!(ObjectHead, layout)
    );
    assert_eq!(
        NATIVE_OBJECT_PAYLOAD_OFFSET,
        std::mem::offset_of!(Object, head) + std::mem::offset_of!(ObjectHead, payload)
    );
    assert_eq!(NATIVE_OBJECT_EXTRAS_ARENA_START_OFFSET, RECORD_ARENA_START_OFFSET);
    assert_eq!(
        NATIVE_OBJECT_EXTRAS_ELEMENT_FACTS_OFFSET,
        RECORD_ELEMENT_FACTS_OFFSET
    );
    assert_eq!(
        NATIVE_OBJECT_EXTRAS_INLINE_VALUES_OFFSET,
        RECORD_INLINE_PROPERTIES_OFFSET
    );

}

#[test]
fn native_object_layout_fields_are_derived_from_the_current_storage_types() {
    let layout = super::super::NATIVE_OBJECT_LAYOUT;
    assert_eq!(layout.extras_record_size, RECORD_SIZE);
    assert_eq!(
        layout.extras_inline_values_offset,
        RECORD_INLINE_PROPERTIES_OFFSET
    );
    assert_eq!(
        layout.extras_element_facts_offset,
        RECORD_ELEMENT_FACTS_OFFSET
    );
    assert_eq!(layout.record_size, std::mem::size_of::<Object>());
    assert_eq!(layout.record_align, std::mem::align_of::<Object>());
    assert_eq!(layout.meta_offset, NATIVE_OBJECT_META_OFFSET);
    assert_eq!(layout.auxiliary_offset, NATIVE_OBJECT_AUXILIARY_OFFSET);
    assert_eq!(layout.payload_offset, NATIVE_OBJECT_PAYLOAD_OFFSET);
    assert_eq!(
        layout.extras_arena_start_offset,
        NATIVE_OBJECT_EXTRAS_ARENA_START_OFFSET
    );
}
