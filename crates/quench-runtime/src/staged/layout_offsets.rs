// The stencil layout numbers: the runtime's heap, value, frame and dispatch offsets as the staged
// rows read them. ONE source. The stencil crate `#[path]`-includes this file (`stencils/layout.rs`
// re-exports it), and the runtime includes it as `crate::staged::layout_offsets`. The `JS_STEP_*`
// offsets are `offset_of!` of the shared `#[repr(C)]` head `staged/js_step_head.rs`, which the
// runtime embeds as the first field of `JsStepDispatch`. The native records' offsets are `offset_of!`
// of the heads in `staged/record_heads.rs` (`ObjectHead`, `NativeViewHead`), which
// the runtime embeds as the first field of `Object`, `Header` and `NativeView`; the shared length and
// mark encodings are `staged/encodings.rs`. Values not yet derived are literals, because a stencil is
// compiled before the runtime; `vm/compiled/base_rows.rs` holds `const` checks that each equals the
// runtime's own `offset_of!` / `size_of` / const, so a drift is a build error there.
//
// A stencil names nothing in the runtime except the frame words of `staged/frame.rs` and the entry
// cell of `staged/call.rs`, which both builds compile.
// The re-exports are the stencils' names (`crate::layout::*`), which the runtime does not read.
#![allow(dead_code, unused_imports)]

use super::object_encoding::{
    ARRAY_RECORD_CAPACITY, DICTIONARY_STORAGE, EXTRAS_FORM, EXTRAS_TAG, EXTRAS_TAG_MASK,
    HEADER_CAPACITY_MASK, INLINE_FORM, INLINE_PROPERTY_COUNT, META_OFFSET, NARROW_FORM,
    NARROW_RUN_TAG, OBJECT_ARRAY, OBJECT_INLINE_STORAGE, OBJECT_RECORD_CAPACITY,
    OCCUPANCY_WORD_BITS, PROTO_ARRAY_RECORD_BASE, PROTO_INDEX_BITS, PROTO_OBJECT_RECORD_BASE,
    RECORDS_PER_BLOCK, RecordBlock, START_MASK, VALUE_VEC_FROZEN, VALUE_VEC_INTEGRITY_BITS,
    WASM_GC_RECORD_CAPACITY,
};
pub(crate) use super::element_run_layout::{
    ELEMENT_RUN_CAPACITY_OFFSET, ELEMENT_RUN_FRONT_OFFSET, ELEMENT_RUN_HEADER_BYTES,
    ELEMENT_RUN_LEN_OFFSET, ELEMENT_RUN_OTHERS_OFFSET, ELEMENT_RUN_OWNERS_OFFSET, ELEMENT_RUN_STRIDE,
};
pub(crate) use super::environment_run_layout::{
    ENVIRONMENT_RUN_EPOCH_OFFSET, ENVIRONMENT_RUN_FLAGS_OFFSET, ENVIRONMENT_RUN_HEADER_BYTES,
    ENVIRONMENT_RUN_LEN_OFFSET, ENVIRONMENT_RUN_PARENT_OFFSET, ENVIRONMENT_RUN_PARENT_RUN_OFFSET,
    ENVIRONMENT_RUN_SPARSE, ENVIRONMENT_RUN_STRIDE, ENVIRONMENT_RUN_TAG,
};
pub(crate) use super::object_extras::{
    RECORD_ARENA_START_OFFSET, RECORD_ELEMENT_FACTS_OFFSET, RECORD_ELEMENTS_OFFSET,
    RECORD_INLINE_PROPERTIES_OFFSET, RECORD_SIZE,
};
pub(crate) use crate::staged::frame::{
    ACTIVATION_BYTES, ACTIVATION_KIND_OFFSET, CONTEXT_WORDS as FRAME_CONTEXT_WORDS,
};

/// The native record layouts, which both builds mount beside this file.
pub use super::native_record_layouts::*;

#[derive(Debug)]
pub struct NativeFieldCacheLayout {
    pub entry_size: usize,
    pub receiver_offset: usize,
    pub holder_offset: usize,
    pub slot_offset: usize,
    pub holder_id_offset: usize,
    pub receiver_complement: u32,
    pub holder_complement: u32,
    pub slot_complement: u32,
    pub own_holder: u32,
}

/// The field cache entry's layout, from its `repr(C)` words and their empty values (`field_cache_layout`).
pub const NATIVE_FIELD_CACHE_LAYOUT: NativeFieldCacheLayout = NativeFieldCacheLayout {
    entry_size: size_of::<super::field_cache_layout::FieldCacheWords>(),
    receiver_offset: core::mem::offset_of!(super::field_cache_layout::FieldCacheWords, receiver),
    holder_offset: core::mem::offset_of!(super::field_cache_layout::FieldCacheWords, holder),
    slot_offset: core::mem::offset_of!(super::field_cache_layout::FieldCacheWords, slot),
    holder_id_offset: core::mem::offset_of!(super::field_cache_layout::FieldCacheWords, holder_id),
    receiver_complement: super::field_cache_layout::EMPTY.receiver,
    holder_complement: super::field_cache_layout::EMPTY.holder,
    slot_complement: super::field_cache_layout::EMPTY.slot,
    own_holder: super::field_cache_layout::NO_HOLDER,
};

pub(crate) use super::encodings::{
    DOUBLE_LEN, ENCODED_LEN, LEN_FLAGS_MASK, NARROW_LEN, Origin, OTHERS_UNKNOWN,
};
/// The first id past the string records' own range: a small string's id is this base plus its bits.
pub(crate) const STRING_RECORD_HOLE: u32 = 1 << 24;
/// A string id whose bits under the mask are the base is small: it names no string record.
pub const SMALL_STRING_ID_MASK: u32 = !(STRING_RECORD_HOLE - 1);
pub const SMALL_STRING_ID_BASE: u32 = STRING_RECORD_HOLE;
/// The value encoding's constants under the stencil's names (`words::*`), each the runtime's own
/// `staged::value_encoding` item. `ValueLayout` and `NarrowLayout` are that file's structs.
pub(crate) use super::value_encoding::{NarrowLayout, ValueLayout};
pub(crate) mod words {
    pub(crate) use super::super::value_encoding::{
        CANONICAL_NAN, DIRECT_ARRAY_TAG, DIRECT_FUNCTION_TAG, DIRECT_ITERATOR_TAG,
        DIRECT_OBJECT_NARROW_CODE, DIRECT_OBJECT_TAG, DIRECT_OBJECT_UPPER, DIRECT_PROMISE_TAG,
        DIRECT_STRING_TAG, FIRST_TAG_FIELD, HEAP_FAMILY_BITS, HEAP_FAMILY_MASK, HEAP_FAMILY_SHIFT,
        LOWER_WORD, NARROW_CODE_MASK, NARROW_CODE_SHIFT, NARROW_HEAP_FAMILIES, NARROW_INDEX_BITS,
        NARROW_INDEX_SHIFT, NARROW_INTEGER_BITS, NARROW_INTEGER_FLAG as NARROW_INT_FLAG,
        TAG_BOOL as FALSE, TAG_DELETED as DELETED, TAG_DELETED as INTERNAL_TAG, TAG_FIELD_SPAN,
        TAG_HEAP as HEAP_TAG, TAG_INT as INT_TAG, TAG_MASK, TAG_NULL as NULL, TAG_SHIFT,
        TAG_TRUE as TRUE, TAG_UNDEFINED as UNDEFINED,
    };
}

/// Byte offsets of the fields of the compiled-code context (`CallContext`) and the dispatch
/// payload (`JsStepDispatch`, behind the context's `adapter_payload`) the rows read.
/// The call context's ABI prefix as the stencils see it: the runtime's `CallContextHead` with the environment
/// and memory values as `u64`, the compiled artifact, table words and diagnostics as bytes (only their
/// pointers are read), the program id as `u32` and the raised completion as three words (an `Option<Raised>`,
/// 24 bytes). `base_rows` checks each against the runtime type.
pub(crate) type CallContextWords =
    super::record_heads::CallContextHead<u64, u8, u8, u8, u32, [usize; 3]>;
pub(crate) const CALL_CONTEXT_ADAPTER_PAYLOAD: usize =
    core::mem::offset_of!(CallContextWords, adapter_payload);
pub(crate) const JS_STEP_LOOP_ENTRY: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, loop_entry);
pub(crate) const JS_STEP_ARRAY_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, array_record_base);
/// The typed view records a view proof reads (`JsStepHead::typed_view_directory`, `typed_view_pages`, `buffer_relocations`).
pub(crate) const JS_STEP_TYPED_VIEW_DIRECTORY: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, typed_view_directory);
pub(crate) const JS_STEP_TYPED_VIEW_PAGES: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, typed_view_pages);
pub(crate) const JS_STEP_BUFFER_RELOCATIONS: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, buffer_relocations);
/// The storage word of the environment window the running activation holds its environment-owned locals in
/// (`JsStepDispatch::environment_storage`), which the environment rows read their slots through
/// (`staged::environment::environment_slot`).
pub(crate) const JS_STEP_ENV_STORAGE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, environment_storage);
/// The empty allocations' cursor and template words (`JsStepHead::object_cursor` and after).
pub(crate) const JS_STEP_OBJECT_CURSOR: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, object_cursor);
pub(crate) const JS_STEP_EMPTY_OBJECT_LAYOUT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, empty_object_layout);
pub(crate) const JS_STEP_EMPTY_OBJECT_PAYLOAD: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, empty_object_payload);
pub(crate) const JS_STEP_ARRAY_CURSOR: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, array_cursor);
pub(crate) const JS_STEP_EMPTY_ARRAY_LAYOUT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, empty_array_layout);
pub(crate) const JS_STEP_EMPTY_ARRAY_PAYLOAD: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, empty_array_payload);
pub(crate) const JS_STEP_ARRAY_CHAIN_INDEX_FREE_ADDRESS: usize = core::mem::offset_of!(
    super::js_step_head::JsStepHead<u8>,
    array_chain_index_free_address
);
/// The activation's local slots and their count (`native_locals`, `local_count`).
pub(crate) const JS_STEP_NATIVE_LOCALS: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, native_locals);
pub(crate) const JS_STEP_LOCAL_COUNT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, local_count);
/// The heap bases a field read through a site's cache entry reads: the object record
/// reservation, the allocator header of the property values (whose base is at
/// `PROPERTY_BUFFER_BASE`) and the field cache entries of the running program.
pub(crate) const JS_STEP_OBJECT_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, object_record_base);
/// The extras arena's record base, which a staged read of an object's extras addresses.
pub(crate) const JS_STEP_EXTRAS_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, extras_record_base);
/// The element arena's run base, which a staged read of an array's header addresses.
pub(crate) const JS_STEP_ELEMENT_RUN_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, element_run_base);
/// The environment arena's run base, which a staged read of an environment's header and slots addresses.
pub(crate) const JS_STEP_ENVIRONMENT_RUN_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, environment_run_base);
pub(crate) const JS_STEP_PROPERTY_BUFFER: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, property_buffer);
/// What a store's barrier reads (`Stage::store_gate`): the object records' mark blocks and their
/// count, and what watches a store (`store_watch`), which an unobserved store requires zero.
pub(crate) const JS_STEP_OBJECT_MARK_BLOCKS: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, object_mark_blocks);
pub(crate) const JS_STEP_OBJECT_MARK_BLOCK_COUNT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, object_mark_block_count);
/// The array records' mark blocks and their count, which an element store's barrier reads
/// (`ElementFrame::array_store_gate`).
pub(crate) const JS_STEP_ARRAY_MARK_BLOCKS: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, array_mark_blocks);
pub(crate) const JS_STEP_ARRAY_MARK_BLOCK_COUNT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, array_mark_block_count);
pub(crate) const JS_STEP_STORE_WATCH: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, store_watch);
/// The `store_watch` bit set while the property arena records its slots' value classes.
pub(crate) const STORE_WATCH_TRACKS: u64 = 1;
/// The `store_watch` counts bit. No heap keeps reference counts now, so it is never set; the
/// native checks that read it (`counts_clear`) still test it.
pub const STORE_WATCH_COUNTS: u64 = 2;
/// The for-in valid-flag table's base (`JsStepHead::for_in_flags`), which a for-in step reads its state's memo at
/// (`staged::iteration::for_in_next`).
pub(crate) const JS_STEP_FOR_IN_FLAGS: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, for_in_flags);
/// The string record range's base, which a string `length` read finds the record from.
pub(crate) const JS_STEP_STRING_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, string_record_base);
/// The Map and Set record range's base, which a method read by name of a collection addresses.
pub(crate) const JS_STEP_COLLECTION_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, collection_record_base);
/// The iterator record range's base, which a direct iterator's step addresses.
pub(crate) const JS_STEP_ITERATOR_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, iterator_record_base);
/// What a store into a function's own properties reads (`StagedRecordSpace::Function`): the function
/// records' mark blocks and their count, as the object records' (`JS_STEP_OBJECT_MARK_BLOCKS`); and the
/// empty string's word, which a function's inferred name replaces (`staged::naming`).
pub(crate) const JS_STEP_FUNCTION_MARK_BLOCKS: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, function_mark_blocks);
pub(crate) const JS_STEP_FUNCTION_MARK_BLOCK_COUNT: usize = core::mem::offset_of!(
    super::js_step_head::JsStepHead<u8>,
    function_mark_block_count
);
pub(crate) const JS_STEP_EMPTY_STRING: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, empty_string);
/// The function record reservation's base (`JsStepDispatch::function_record_base`).
pub(crate) const JS_STEP_FUNCTION_RECORD_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, function_record_base);
pub(crate) const JS_STEP_FIELD_ENTRIES: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, field_entries);
/// The base pointer's offset within a property buffer: the head is the buffer's first field (`PropertyBuffer::head`).
pub(crate) const PROPERTY_BUFFER_BASE: usize =
    core::mem::offset_of!(super::property_buffer::PropertyBufferHead<u8>, base);
/// Bits of a body's capture word that hold the dense slots' address; the slot count sits above
/// them (`entry_cell::CAPTURE_ADDRESS_BITS`), and the pad is what a shift pair clears them with.
pub const CAPTURE_ADDRESS_PAD: u32 = u64::BITS - super::shared_words::CAPTURE_ADDRESS_BITS;
/// The record a completed body names (`LANE_BODY_RETURNED`).
pub(crate) const JS_STEP_RETURNED_PC: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, returned_pc);
/// More `JsStepDispatch` fields the call rows read: the lane body's VM, residual and lane
/// context (a helper call's first three arguments), the lane stack's free span and the shadow
/// frames' span. Checked against the runtime by `stencil_layout_matches`.
pub(crate) const JS_STEP_VM: usize = core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, vm);
pub(crate) const JS_STEP_RESIDUAL: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, residual);
pub(crate) const JS_STEP_LANE_CONTEXT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, lane_context);
pub(crate) const JS_STEP_CALLEE_ACC: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, callee_acc);
/// The lane stack's words (`Vm::lane_stack_words`): the addresses of the values' and the activations' tops,
/// the end of the values' room and the end of the frames' room.
pub(crate) const JS_STEP_LANE_VALUES_TOP: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, lane_values_top);
pub(crate) const JS_STEP_LANE_VALUES_END: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, lane_values_end);
/// The plain-frame words a native frame's header bumps (`PlainFrames`), and the body table each depth indexes.
/// (reconciled with u-jit F5 on merge)
pub(crate) const JS_STEP_PLAIN_DEPTH: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, plain_depth);
pub(crate) const PLAIN_DEPTH_LIMIT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, plain_depth_limit);
pub(crate) const JS_STEP_BODY_TABLE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, body_table);
pub(crate) const JS_STEP_BODY_TOP: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, body_top);
pub(crate) const JS_STEP_NATIVE_TABLE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, native_table);
pub(crate) const JS_STEP_INVALIDATION_TABLE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, invalidation_table);
pub(crate) const JS_STEP_POP_OBSERVED_HEADER: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, pop_observed_header);
pub(crate) const JS_STEP_ACTIVATION_COUNT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, activation_count);
pub(crate) const JS_STEP_ACTIVATION_LIMIT: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, activation_limit);
/// The entry cell's run counters, and the unit a raised run adds (`entry_cell::RAISED_RUN`). The entry cell's
/// offsets come from `staged::call`, which the Wasm rows' family does not compile (`stencil_family`).
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_COUNTERS_AT: usize = crate::staged::call::ENTRY_CELL.counters_offset as usize;
pub const RAISED_RUN: u64 = 1 << u32::BITS;

/// The running activation's receiver and body-capture words live in its window's header
/// (`staged::frame::CONTEXT_THIS`, `CONTEXT_BODY`); the stencils read them at `context_word(frame, ..)`.
pub(crate) const CONTEXT_THIS: usize = crate::staged::frame::CONTEXT_THIS;
pub(crate) const CONTEXT_BODY: usize = crate::staged::frame::CONTEXT_BODY;
/// The closure environment and captures pointer a linked activation's interpreter reads (`staged::frame::CONTEXT_ENV`, `CONTEXT_CAPTURE`).
pub(crate) const CONTEXT_ENV: usize = crate::staged::frame::CONTEXT_ENV;
pub(crate) const CONTEXT_CAPTURE: usize = crate::staged::frame::CONTEXT_CAPTURE;

/// The entry cell's entry, recovery and body words (`EntryCell`), and the recovery space's
/// values and activations (`LaneRecoverySpace`).
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_ENTRY_AT: usize = crate::staged::call::ENTRY_CELL.entry_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_RECOVERY_AT: usize = crate::staged::call::ENTRY_CELL.recovery_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_BODY_AT: usize = crate::staged::call::ENTRY_CELL.body_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_ROWS_AT: usize = crate::staged::call::ENTRY_CELL.rows_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_PROVEN_AT: usize = crate::staged::call::ENTRY_CELL.proven_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_NUMBERS_AT: usize = crate::staged::call::ENTRY_CELL.numbers_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_USES_THIS_AT: usize =
    crate::staged::call::ENTRY_CELL.uses_this_offset as usize;
#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
pub(crate) const CELL_INVALIDATION_AT: usize =
    crate::staged::call::ENTRY_CELL.invalidation_offset as usize;
pub(crate) const RECOVERY_VALUES_AT: usize = 0;
pub(crate) const RECOVERY_ACTIVATIONS_AT: usize = 8;

/// The arena bases a string's units are read at (`Table::LatinUnits`, `Table::WideUnits`), beside the
/// record base (`JS_STEP_STRING_RECORD_BASE`): the Latin-1 arena's and the wide arena's.
pub(crate) const JS_STEP_STRING_LATIN1_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, string_latin1_base);
pub(crate) const JS_STEP_STRING_WIDE_BASE: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, string_wide_base);
/// What an inline-cache row reads of the dispatch payload (`stencils/ic_rows.rs`): whether stores
/// are specialized.
pub(crate) const JS_STEP_STORES_SPECIALIZED: usize =
    core::mem::offset_of!(super::js_step_head::JsStepHead<u8>, stores_specialized);
/// The object layout table's fixed address (`heap::layouts::table_base`): a row reads an entry
/// with the address as its displacement. On x86-64 Linux a low address is in a sign-extended
/// 32-bit displacement's reach; on Apple AArch64 the dyld shared cache slides through ~6–12 GiB,
/// so the 32 MiB table is mapped at 4 TiB (`0x400_0000_0000`), clear of the shared region and
/// below `MALLOC_NANO`, and still loads in one `movz` instruction.
#[cfg(not(all(target_arch = "aarch64", target_vendor = "apple")))]
pub(crate) const LAYOUT_TABLE_BASE: u64 = 0x7000_0000;
#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
pub(crate) const LAYOUT_TABLE_BASE: u64 = 0x400_0000_0000;
/// Distinct headers the layout table holds: 32 MiB of address space, resident only where written.
pub const LAYOUT_CAPACITY: usize = 1 << 22;
