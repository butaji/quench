//! The native readers' views of the fixed records (object, function, array, record cursor, typed
//! array, environment, Wasm GC): every offset is `offset_of!` of the heads in `record_heads.rs`. Mounted
//! beside `layout_offsets` in the runtime (`staged`) and the stencil crate (`stencils/layout.rs`), which
//! re-exports it; the runtime's `heap` checks each value against its own types.
#![allow(dead_code, unused_imports)]

use super::object_encoding::{
    ARRAY_RECORD_CAPACITY, DICTIONARY_STORAGE, EXOTIC_ACCESS, EXTRAS_FORM, EXTRAS_TAG,
    EXTRAS_TAG_MASK, HEADER_CAPACITY_MASK, INDEXED_DESCRIPTORS_FACT, INLINE_FORM,
    INLINE_PROPERTY_COUNT, IS_META_DESCRIPTOR_FLAG, LENGTH_DESCRIPTOR_FACT,
    META_DESCRIPTOR_BITS, META_DESCRIPTOR_FLAG, META_OFFSET, NARROW_FORM, NARROW_RUN_TAG,
    OBJECT_ARRAY, OBJECT_INLINE_STORAGE, OBJECT_RECORD_CAPACITY, OCCUPANCY_WORD_BITS,
    PROTO_ARRAY_RECORD_BASE, PROTO_INDEX_BITS, PROTO_OBJECT_RECORD_BASE, PROTOTYPE_FACT,
    RECORDS_PER_BLOCK, RecordBlock, SPARSE_ELEMENTS_FACT, START_MASK, VALUE_VEC_FROZEN,
    VALUE_VEC_INTEGRITY_BITS, WASM_GC_RECORD_CAPACITY,
};
use super::object_extras::ObjectExtrasWords;

/// The native reader's view of an ordinary object record and its out-of-line property words.
///
/// Generated code may resolve only a current direct-object Value to a live record, must
/// compare its exact auxiliary shape (which also excludes dictionary storage), and must
/// finish before any safepoint or property-arena mutation. `properties` pointers are scoped
/// to one synchronous no-safepoint execution because growth and compaction can move the arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeObjectLayout {
    pub record_capacity: usize,
    pub record_size: usize,
    pub record_align: usize,
    /// Where a record keeps its layout id (`heap::layouts`).
    pub layout_offset: usize,
    /// Where a layout's table entry keeps the `meta` and auxiliary words.
    pub meta_offset: usize,
    pub auxiliary_offset: usize,
    pub payload_offset: usize,
    pub extras_arena_start_offset: usize,
    pub extras_element_facts_offset: usize,
    /// The auxiliary bit of exotic property access (`object_encoding::EXOTIC_ACCESS`).
    pub exotic_access_mask: u32,
    /// The auxiliary bit of an object with a metadata descriptor (`object_encoding::META_DESCRIPTOR_FLAG`).
    pub meta_descriptor_flag: u32,
    /// Both metadata-descriptor auxiliary bits (`object_encoding::META_DESCRIPTOR_BITS`).
    pub meta_descriptor_bits: u32,
    /// The element facts that keep a native store from replacing a present element in place: an
    /// index-keyed descriptor, a prototype's dependents (`elements::object_writable_header`).
    pub replace_blocking_facts: u8,
    /// The element facts that keep a native store from resizing an array in place.
    pub resize_blocking_facts: u8,
    pub extras_inline_values_offset: usize,
    pub inline_storage_mask: u32,
    pub array_mask: u32,
    pub storage_start_mask: u32,
    pub dictionary_mask: u32,
    /// The auxiliary word's storage-form bits (`value_vec::INLINE_FORM`, `EXTRAS_FORM`,
    /// `NARROW_FORM`), which a recorded shape leaves out: a guard of a recorded shape masks
    /// them off the word.
    pub inline_form: u32,
    pub extras_form: u32,
    pub narrow_form: u32,
    pub narrow_run_tag: u64,
    /// The meta bits of an object that is not extensible or is frozen (`VALUE_VEC_INTEGRITY_BITS`).
    pub integrity_mask: u32,
    pub inline_property_count: usize,
    pub extras_tag: u64,
    pub extras_tag_mask: u64,
    pub proto_mask: u32,
    pub proto_record_base: u32,
    pub proto_record_end: u32,
    pub mark_records_per_block: usize,
    pub mark_word_bits: usize,
    pub mark_block_size: usize,
    pub mark_offset: usize,
    pub property_value_size: usize,
    pub property_value_align: usize,
}

pub const NATIVE_OBJECT_LAYOUT: NativeObjectLayout = NativeObjectLayout {
    record_capacity: OBJECT_RECORD_CAPACITY,
    record_size: size_of::<super::record_heads::ObjectHead>(),
    record_align: align_of::<super::record_heads::ObjectHead>(),
    layout_offset: core::mem::offset_of!(super::record_heads::ObjectHead, layout),
    meta_offset: META_OFFSET,
    auxiliary_offset: 0,
    payload_offset: core::mem::offset_of!(super::record_heads::ObjectHead, payload),
    extras_arena_start_offset: core::mem::offset_of!(ObjectExtrasWords, arena_start),
    extras_element_facts_offset: core::mem::offset_of!(ObjectExtrasWords, element_facts),
    exotic_access_mask: EXOTIC_ACCESS,
    meta_descriptor_flag: META_DESCRIPTOR_FLAG,
    meta_descriptor_bits: META_DESCRIPTOR_BITS,
    replace_blocking_facts: INDEXED_DESCRIPTORS_FACT | PROTOTYPE_FACT,
    resize_blocking_facts: INDEXED_DESCRIPTORS_FACT
        | LENGTH_DESCRIPTOR_FACT
        | SPARSE_ELEMENTS_FACT
        | PROTOTYPE_FACT,
    extras_inline_values_offset: core::mem::offset_of!(ObjectExtrasWords, inline_properties),
    inline_storage_mask: OBJECT_INLINE_STORAGE,
    array_mask: OBJECT_ARRAY,
    storage_start_mask: START_MASK,
    dictionary_mask: DICTIONARY_STORAGE,
    inline_form: INLINE_FORM,
    extras_form: EXTRAS_FORM,
    narrow_form: NARROW_FORM,
    narrow_run_tag: NARROW_RUN_TAG,
    integrity_mask: VALUE_VEC_INTEGRITY_BITS,
    inline_property_count: INLINE_PROPERTY_COUNT,
    extras_tag: EXTRAS_TAG,
    extras_tag_mask: EXTRAS_TAG_MASK,
    proto_mask: PROTO_INDEX_BITS,
    proto_record_base: PROTO_OBJECT_RECORD_BASE,
    proto_record_end: PROTO_ARRAY_RECORD_BASE,
    mark_records_per_block: RECORDS_PER_BLOCK,
    mark_word_bits: OCCUPANCY_WORD_BITS,
    mark_block_size: size_of::<RecordBlock>(),
    mark_offset: core::mem::offset_of!(RecordBlock, marked),
    property_value_size: size_of::<u64>(),
    property_value_align: align_of::<u64>(),
};

/// The native reader's view of a function record: its own properties are the `Object` at
/// `object_offset`, whose words `NATIVE_OBJECT_LAYOUT` names. The record is `repr(C)`, so the layout
/// is the declaration's. Generated code reads and, through the function space's barrier
/// (`StagedRecordSpace::Function`, `emit_unlogged_property_store_guard`), stores them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeFunctionLayout {
    pub record_size: usize,
    pub object_offset: usize,
}

/// The function record as the stencils see it: the runtime's `FunctionRecord` with words of the same size and
/// alignment in its fields (`Object` is an `ObjectHead`; `FunctionKind` is 12 bytes, align 4; `Value` a `u64`).
/// `base_rows` checks each against the runtime type.
pub(crate) type FunctionRecordWords =
    super::record_heads::FunctionRecord<super::record_heads::ObjectHead, [u32; 3], u64>;

pub const NATIVE_FUNCTION_LAYOUT: NativeFunctionLayout = NativeFunctionLayout {
    record_size: size_of::<FunctionRecordWords>(),
    object_offset: core::mem::offset_of!(FunctionRecordWords, object),
};

/// The native reader's view of an ordinary array's fixed record and dense backing.
///
/// Every field is derived from the storage types below; this is a projection of the heap's
/// representation, not a second copy of its length or element state. A consumer resolves the
/// current live array record from the current rooted `Value`, then loads its current
/// `ArrayElements` header and backing on every access. It must not retain a record or backing
/// pointer across a VM safepoint: record addresses are stable for the heap lifetime, but a
/// copy-on-write array mutation can replace and free its backing. The read itself must not
/// call into the VM or permit collection while the borrowed raw pointers are in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeArrayLayout {
    pub record_capacity: usize,
    pub record_size: usize,
    pub record_align: usize,
    /// Where an array record keeps its backing's header pointer without extras: its
    /// object's payload word. With extras, that word points at them (`NATIVE_OBJECT_LAYOUT`'s
    /// extras tag), and they keep the pointer at `extras_elements_offset`.
    pub elements_offset: usize,
    pub extras_elements_offset: usize,
    pub elements_header_offset: usize,
    pub header_length_offset: usize,
    pub header_values_offset: usize,
    /// The backing's owner count, one where no other array shares it.
    pub header_owners_offset: usize,
    /// The backing's capacity word: the values it has room for, under `capacity_mask`.
    pub header_capacity_offset: usize,
    pub capacity_mask: u32,
    /// The record's object part, whose meta and payload words `NATIVE_OBJECT_LAYOUT` names.
    pub object_offset: usize,
    /// The meta bit of a frozen array.
    pub frozen_mask: u32,
    /// The meta bits of an array whose elements may not all be added or removed: frozen, or
    /// not extensible.
    pub integrity_mask: u32,
}

pub const NATIVE_ARRAY_LAYOUT: NativeArrayLayout = NativeArrayLayout {
    record_capacity: ARRAY_RECORD_CAPACITY,
    record_size: size_of::<super::record_heads::ObjectHead>(),
    record_align: align_of::<super::record_heads::ObjectHead>(),
    elements_offset: core::mem::offset_of!(super::record_heads::ObjectHead, payload),
    extras_elements_offset: core::mem::offset_of!(ObjectExtrasWords, elements),
    elements_header_offset: 0,
    header_length_offset: core::mem::offset_of!(super::record_heads::ArrayHeaderHead, len),
    header_values_offset: size_of::<super::record_heads::ArrayHeaderHead>(),
    header_owners_offset: core::mem::offset_of!(super::record_heads::ArrayHeaderHead, owners),
    header_capacity_offset: core::mem::offset_of!(super::record_heads::ArrayHeaderHead, capacity),
    capacity_mask: HEADER_CAPACITY_MASK,
    object_offset: 0,
    frozen_mask: VALUE_VEC_FROZEN,
    integrity_mask: VALUE_VEC_INTEGRITY_BITS,
};

/// The native view of a hot record space's allocation cursor (`records::RecordCursor`): the run
/// `[next, limit)` of fresh ids whose occupancy is already set. An inline allocation loads
/// `next` and `limit`, and when `next < limit` stores `next + 1`, takes the old `next` as the
/// record id, and writes the record at the space's base plus `id * record_size`. Otherwise it
/// calls out to `Heap::alloc_*`, which refills the run (`RecordSpace::cursor_refill`), then
/// `retire_cursor` at each collection frees the unallocated rest. Its words are `u32`s.
/// Generated code reads only the two offsets; the cursor's size is pinned below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeRecordCursorLayout {
    pub next_offset: usize,
    pub limit_offset: usize,
}

pub const NATIVE_RECORD_CURSOR_LAYOUT: NativeRecordCursorLayout = NativeRecordCursorLayout {
    next_offset: 0,
    limit_offset: size_of::<u32>(),
};

/// The native reader's view of a typed array's record: the table entry holds the record's
/// address (`entry_size` bytes), a slot's page is `slot >> page_shift` of the directory and its
/// entry `slot & page_mask` of that page, and these are the byte offsets of the prefix's fields
/// from the record. A consumer resolves a typed array's value to its entry by the slot index, proves the
/// record's kind, that its `stamp` is the current `buffer_relocations` and that it is not
/// `detached`, and reads `data` and `length`; a store also requires the bytes `unshared`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeTypedArrayLayout {
    pub entry_size: usize,
    pub page_shift: u32,
    pub page_mask: usize,
    pub kind_offset: usize,
    pub detached_offset: usize,
    pub unshared_offset: usize,
    pub data_offset: usize,
    pub length_offset: usize,
    pub stamp_offset: usize,
}

pub const NATIVE_TYPED_ARRAY_LAYOUT: NativeTypedArrayLayout = NativeTypedArrayLayout {
    entry_size: size_of::<usize>(),
    page_shift: TYPED_PAGE_SHIFT,
    page_mask: (1 << TYPED_PAGE_SHIFT) - 1,
    kind_offset: core::mem::offset_of!(super::record_heads::NativeViewHead, kind),
    detached_offset: core::mem::offset_of!(super::record_heads::NativeViewHead, detached),
    unshared_offset: core::mem::offset_of!(super::record_heads::NativeViewHead, unshared),
    data_offset: core::mem::offset_of!(super::record_heads::NativeViewHead, data),
    length_offset: core::mem::offset_of!(super::record_heads::NativeViewHead, length),
    stamp_offset: core::mem::offset_of!(super::record_heads::NativeViewHead, stamp),
};

/// The typed-array view table's page shift: a slot's page is `slot >> TYPED_PAGE_SHIFT`, its entry the
/// slot's low bits (`heap::typed_view`). A page of entries is one 4 KiB memory page, so the first
/// typed array in a range of slots zeroes and keeps resident no more than that.
pub(crate) const TYPED_PAGE_SHIFT: u32 = 9;

/// Where a loop entry record keeps an array's element count, after the elements' address (`LoopEntry::push_array`).
pub(crate) const LOOP_ENTRY_ARRAY_COUNT_AT: u64 = size_of::<u64>() as u64;

/// The runtime's `TypedArrayKind` (`heap/cell/typed_array_catalog.rs`, mounted once for both builds).
pub(crate) use super::typed_array_catalog::TypedArrayKind;

/// Layout facts for code generators reading a dense environment-slot storage
/// (`EnvironmentSlots::dense`, `dense_plain`): the storage word holds a pointer to the slice
/// header; the header's top bit marks a sparse storage and the rest is the length; the
/// slots follow the header, one `Value` word each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeEnvironmentLayout {
    /// Offset in the storage word of the header pointer.
    pub header_pointer_offset: i32,
    /// Header bit set on a sparse storage; the length is the other bits.
    pub sparse_mark: u64,
    /// Offset from the header to the first slot.
    pub slots_offset: u64,
    pub slot_size: u64,
}

pub const NATIVE_ENVIRONMENT_LAYOUT: NativeEnvironmentLayout = NativeEnvironmentLayout {
    header_pointer_offset: 0,
    sparse_mark: super::encodings::MARK_BIT as u64,
    slots_offset: size_of::<usize>() as u64,
    slot_size: size_of::<u64>() as u64,
};

/// A Wasm GC object's record (`record_heads::WasmGcHead`): where its payload's address, length and type
/// index sit, so compiled code reads a field's slot inline. The record's stride is the record space's
/// element size (`WasmGcRecord`, which the head starts), not the head's, so it is not named here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeWasmGcLayout {
    pub record_capacity: usize,
    pub payload_offset: usize,
    pub length_offset: usize,
    pub type_offset: usize,
}

pub const NATIVE_WASM_GC_LAYOUT: NativeWasmGcLayout = NativeWasmGcLayout {
    record_capacity: WASM_GC_RECORD_CAPACITY,
    payload_offset: core::mem::offset_of!(super::record_heads::WasmGcHead, payload),
    length_offset: core::mem::offset_of!(super::record_heads::WasmGcHead, length),
    type_offset: core::mem::offset_of!(super::record_heads::WasmGcHead, ty),
};
