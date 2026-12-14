//! The stencil layout numbers (`layout_offsets`, shared with the stencils by `#[path]`) checked against the
//! runtime's own layouts, beside them: each is a `const` check against the runtime's `offset_of!`, `size_of` or
//! layout const, so the tiers need not see the layouts to check them.

use super::layout_offsets as L;
use std::mem::offset_of;

// The stencils' stand-in words for the call context's head and the function record (`layout_offsets::CallContextWords`,
// `FunctionRecordWords`) have their runtime fields' sizes and alignments, so their `offset_of!` values are the runtime's.
const _: () = assert!(
    std::mem::size_of::<crate::Value>() == std::mem::size_of::<u64>()
        && std::mem::align_of::<crate::Value>() == std::mem::align_of::<u64>()
);
const _: () = assert!(
    std::mem::size_of::<crate::vm::ProgramId>() == std::mem::size_of::<u32>()
        && std::mem::align_of::<crate::vm::ProgramId>() == std::mem::align_of::<u32>()
);
const _: () = assert!(
    std::mem::size_of::<crate::heap::Object>()
        == std::mem::size_of::<crate::staged::record_heads::ObjectHead>()
        && std::mem::align_of::<crate::heap::Object>()
            == std::mem::align_of::<crate::staged::record_heads::ObjectHead>()
);
const _: () = assert!(
    std::mem::size_of::<crate::staged::record_heads::KindWords>() == 12
        && std::mem::align_of::<crate::staged::record_heads::KindWords>() == 4
);
const _: () = assert!(
    std::mem::size_of::<crate::heap::FunctionRecord>() == L::NATIVE_FUNCTION_LAYOUT.record_size
);
// The layout structs the runtime does not share by type: every field of each is the runtime's.
// NATIVE_FIELD_CACHE_LAYOUT
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.entry_size == L::NATIVE_FIELD_CACHE_LAYOUT.entry_size
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.receiver_offset
        == L::NATIVE_FIELD_CACHE_LAYOUT.receiver_offset
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.holder_offset
        == L::NATIVE_FIELD_CACHE_LAYOUT.holder_offset
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.slot_offset == L::NATIVE_FIELD_CACHE_LAYOUT.slot_offset
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.holder_id_offset
        == L::NATIVE_FIELD_CACHE_LAYOUT.holder_id_offset
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.receiver_complement
        == L::NATIVE_FIELD_CACHE_LAYOUT.receiver_complement
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.holder_complement
        == L::NATIVE_FIELD_CACHE_LAYOUT.holder_complement
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.slot_complement
        == L::NATIVE_FIELD_CACHE_LAYOUT.slot_complement
);
const _: () = assert!(
    crate::vm::NATIVE_FIELD_CACHE_LAYOUT.own_holder == L::NATIVE_FIELD_CACHE_LAYOUT.own_holder
);
// NATIVE_WASM_GC_LAYOUT: the record's head is its first field, so its words are the record's, and the
// payload words are the head's (`WasmGcRecord` is `repr(C)` with the head first).
const _: () = assert!(
    L::NATIVE_WASM_GC_LAYOUT.record_capacity
        == crate::staged::object_encoding::WASM_GC_RECORD_CAPACITY
);
const _: () = assert!(
    L::NATIVE_WASM_GC_LAYOUT.payload_offset
        == offset_of!(crate::staged::record_heads::WasmGcHead, payload)
);
const _: () = assert!(
    L::NATIVE_WASM_GC_LAYOUT.length_offset
        == offset_of!(crate::staged::record_heads::WasmGcHead, length)
);
const _: () = assert!(
    L::NATIVE_WASM_GC_LAYOUT.type_offset == offset_of!(crate::staged::record_heads::WasmGcHead, ty)
);
