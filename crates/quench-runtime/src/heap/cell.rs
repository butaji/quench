use super::root::WeakHandle;
use super::{
    ArrayElements, BufferBytes, PromiseCell, array_elements, array_proofs, dependencies, layouts,
    thin_slice,
};
use super::{WeakMapEntries, WeakSetEntries};
use crate::bytecode::Atom;
use crate::staged::record_heads::ObjectHead;
use crate::value::{HeapReference, Value};
use crate::value_vec::{
    INLINE_PROPERTY_COUNT, VALUE_VEC_INTEGRITY_BITS, VALUE_VEC_START_BITS, ValueArena, ValueVec,
};
use crate::vm::program_store::ProgramId;
use crate::vm::wtf16::JsString;
use std::rc::Rc;

mod array_object;
#[cfg(test)]
mod array_record_tests;
mod await_state;
#[cfg(test)]
mod cell_layout_tests;
mod cell_variants;
mod global_values;
mod modes;
mod prototype_values;
mod shape_id;
mod snapshot;
mod typed_array_kind;
mod wasm_fields;
pub use cell_variants::*;
mod environment_slots;
mod native_dispatch;
mod native_kinds;
mod object_layout;
#[cfg(test)]
mod object_payload_tests;
mod object_state;
mod object_storage;
pub use await_state::{AwaitKind, AwaitRole, AwaitState};
#[cfg(feature = "test-support")]
pub use global_values::new_table;
#[allow(unused_imports)]
pub use global_values::{
    GlobalCell, GlobalFact, GlobalLayoutFact, global_layout_fact, global_value_fact,
    note_global_shadowed, note_global_write, subscribe_global_layout, subscribe_global_value,
};
pub(crate) use modes::{ElementFacts, HelperPhase, ObjectBrand, ViewLength};
#[allow(unused_imports)]
pub use prototype_values::{
    PrototypeValueWatch, hold_prototype_values, subscribe_prototype_layouts,
    subscribe_prototype_values, watch_prototype_values,
};
pub(crate) use typed_array_kind::for_each_typed_array;
pub use typed_array_kind::{TYPED_ARRAYS, TypedArrayKind, TypedArrayRow};
pub use wasm_fields::{TableTarget, TableWords, WasmGcFields, WasmGcRecord, WasmTableElements};
mod natives;
pub use natives::Native;
mod environment_record;
mod environment_slot;
mod host_records;
mod iterator_cells;
mod object_extras;
mod object_proto;
mod object_record;
mod payload_cells;
mod record_cells;
mod stack_records;
mod value_key_map;
mod wasm_cells;
pub(crate) use environment_record::ENVIRONMENT_PREFIX_WORDS;
pub use environment_record::EnvironmentBindings;
pub use environment_record::EnvironmentRecord;
pub use environment_record::EnvironmentScope;
pub use environment_record::EnvironmentScopeRef;
pub use environment_record::EnvironmentSlots;
pub use environment_record::IN_PLACE_SLOTS_WORDS;
use environment_record::INLINE_SCOPE_TAG;
#[quench_macros::test_visible]
pub(crate) use environment_record::SPARSE_CLONE_MIN_SLOTS;
use environment_record::SPARSE_ENTRIES_START;
use environment_record::SPARSE_ENTRY_WORDS;
pub(crate) use environment_slot::EnvironmentSlot;
pub(crate) use environment_slot::EnvironmentSlotState;
pub(crate) use environment_slot::SlotUse;
#[quench_macros::test_visible]
pub(crate) use host_records::FinalizationEntries;
#[quench_macros::test_visible]
pub(crate) use host_records::FinalizationEntry;
pub use host_records::PrivateBrand;
pub use host_records::ProxyKind;
pub(crate) use iterator_cells::ArrayFromAsyncAwait;
pub(crate) use iterator_cells::ArrayFromAsyncState;
pub use iterator_cells::FunctionKind;
pub use iterator_cells::IteratorConsumer;
pub use iterator_cells::IteratorExt;
pub use iterator_cells::IteratorHelper;
pub use iterator_cells::IteratorKind;
pub(crate) use iterator_cells::IteratorZipMode;
pub(crate) use object_extras::DescriptorHooks;
use object_extras::ObjectExtras;
use object_extras::PrototypeLookupState;
use object_extras::RareExtras;
pub(crate) use object_extras::StructuredSerialization;
use object_proto::ARRAY_PROTO_WINDOW;
use object_proto::COLLECTION_PROTO_WINDOW;
use object_proto::FUNCTION_PROTO_WINDOW;
use object_proto::ITERATOR_PROTO_WINDOW;
pub(crate) use object_proto::LEGACY_SLOT_CAPACITY;
use object_proto::OBJECT_PROTO_WINDOW;
use object_proto::PROMISE_PROTO_WINDOW;
use object_proto::PROTO_COLLECTION_RECORD_BASE;
use object_proto::PROTO_FUNCTION_RECORD_BASE;
use object_proto::PROTO_ITERATOR_RECORD_BASE;
use object_proto::PROTO_NULL;
use object_proto::PROTO_PROMISE_RECORD_BASE;
use object_proto::PROTO_RECORD_END;
use object_proto::PROTO_UNDEFINED;
pub use object_proto::ProtoLink;
use object_proto::overflow_link;
use object_proto::windowed;
pub use object_record::ArrayObject;
use object_record::DisplacedInline;
use object_record::EMPTY_POSITION;
pub(crate) use object_record::ExactStorage;
pub use object_record::InlineObjectHeader;
pub(super) use object_record::NATIVE_ARRAY_ELEMENTS_OFFSET;
pub(super) use object_record::NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET;
pub(super) use object_record::NATIVE_ARRAY_OBJECT_OFFSET;
pub(super) use object_record::NATIVE_ARRAY_RECORD_ALIGN;
pub(super) use object_record::NATIVE_ARRAY_RECORD_SIZE;
pub(super) use object_record::NATIVE_COLLECTION_OBJECT_OFFSET;
pub(super) use object_record::NATIVE_COLLECTION_RECORD_SIZE;
pub(super) use object_record::NATIVE_FUNCTION_OBJECT_OFFSET;
pub(super) use object_record::NATIVE_FUNCTION_RECORD_SIZE;
pub(super) use object_record::NATIVE_OBJECT_ARRAY_MASK;
pub(super) use object_record::NATIVE_OBJECT_AUXILIARY_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_EXTRAS_ARENA_START_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_EXTRAS_ELEMENT_FACTS_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_EXTRAS_FORM;
pub(super) use object_record::NATIVE_OBJECT_EXTRAS_INLINE_VALUES_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_EXTRAS_TAG;
pub(super) use object_record::NATIVE_OBJECT_EXTRAS_TAG_MASK;
pub(super) use object_record::NATIVE_OBJECT_INLINE_FORM;
pub(super) use object_record::NATIVE_OBJECT_INLINE_STORAGE_MASK;
pub(super) use object_record::NATIVE_OBJECT_LAYOUT_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_META_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_NARROW_RUN_TAG;
pub(super) use object_record::NATIVE_OBJECT_PAYLOAD_OFFSET;
pub(super) use object_record::NATIVE_OBJECT_PROTO_MASK;
pub(super) use object_record::NATIVE_OBJECT_PROTO_RECORD_BASE;
pub(super) use object_record::NATIVE_OBJECT_PROTO_RECORD_END;
pub(super) use object_record::NATIVE_OBJECT_RECORD_ALIGN;
pub(super) use object_record::NATIVE_OBJECT_RECORD_SIZE;
pub use object_record::Object;
pub use object_record::PlainPropertyStorage;
use object_record::header_word;
pub use payload_cells::IsoDateTimeFields;
pub(crate) use payload_cells::RegExpLegacyOwner;
pub(crate) use payload_cells::RegExpMatcher;
pub(crate) use payload_cells::RegExpMeta;
pub use payload_cells::SymbolData;
pub(crate) use payload_cells::SymbolKind;
pub use payload_cells::ZonedInstant;
pub(crate) use record_cells::BufferViewObject;
pub(crate) use record_cells::CollectionRecord;
pub use record_cells::CollectionStorage;
pub use record_cells::FunctionRecord;
pub use record_cells::IteratorRecord;
pub(super) use record_cells::NATIVE_VIEW_OFFSET;
pub use stack_records::CallSiteLocation;
pub use stack_records::CallSiteName;
pub use stack_records::CallSiteRecord;
pub use stack_records::StackData;
pub(crate) use value_key_map::{NormalizedKey, ValueKeyMap, normalize_value_key};
pub(crate) use wasm_cells::WasmGlobalHeader;
#[quench_macros::test_visible]
pub(crate) use wasm_cells::WasmHostMemcpyTarget;
#[quench_macros::test_visible]
pub(crate) use wasm_cells::WasmHostTarget;
pub use wasm_cells::WasmMemoryHeader;
pub(crate) use wasm_cells::WasmObjectSlot;

/// Retires all code and watches that hold a prototype's value as a constant at a shared
/// prototype-layout event (collection freeing a prototype, shape compaction, or an unwatched
/// prototype changing layout): a layout change moves what a slot holds.
pub(crate) fn advance_prototype_layout_epoch() {
    prototype_values::reset();
}

use crate::staged::object_encoding::PROTO_RECORD_WINDOW;
/// Cells a heap may hold so that any of them can be a prototype (`staged::object_encoding`), and
/// the link layout generated code reads: the legacy slots, then the object window, then the array
/// window, each `PROTO_RECORD_WINDOW` links and aligned to it.
pub(crate) use crate::staged::object_encoding::{
    MAX_HEAP_CELLS, PROTO_ARRAY_RECORD_BASE, PROTO_INDEX_BITS, PROTO_OBJECT_RECORD_BASE,
};
const _: () =
    assert!(PROTO_ARRAY_RECORD_BASE == PROTO_OBJECT_RECORD_BASE + OBJECT_PROTO_WINDOW as u32);
const _: () = assert!(PROTO_RECORD_END < PROTO_UNDEFINED);
const _: () = assert!(PROTO_OBJECT_RECORD_BASE.is_multiple_of(OBJECT_PROTO_WINDOW as u32));
const _: () = assert!(PROTO_ARRAY_RECORD_BASE.is_multiple_of(ARRAY_PROTO_WINDOW as u32));
const _: () = assert!(PROTO_FUNCTION_RECORD_BASE.is_multiple_of(FUNCTION_PROTO_WINDOW as u32));
const _: () = assert!(PROTO_PROMISE_RECORD_BASE.is_multiple_of(PROMISE_PROTO_WINDOW as u32));
const _: () = assert!(PROTO_ITERATOR_RECORD_BASE.is_multiple_of(ITERATOR_PROTO_WINDOW as u32));
const _: () = assert!(PROTO_COLLECTION_RECORD_BASE.is_multiple_of(COLLECTION_PROTO_WINDOW as u32));
const _: () = assert!(LEGACY_SLOT_CAPACITY <= PROTO_OBJECT_RECORD_BASE as usize);

use crate::staged::object_encoding::{
    DENSE_ORIGIN_ONE, EXTRAS_TAG, EXTRAS_TAG_MASK, NARROW_RUN_TAG, OBJECT_ARRAY,
    OBJECT_INLINE_STORAGE, PROTO_METATABLE,
};
// A plain object's `PROTO_METATABLE` is the bit no shape and no storage form uses.
const _: () = assert!(
    PROTO_METATABLE
        & (crate::value_vec::STORAGE_FORM
            | crate::value_vec::CONSTANT_FORM
            | crate::value_vec::DICTIONARY_STORAGE
            | crate::value_vec::EXOTIC_ACCESS)
        == 0
);
const _: () = assert!(
    PROTO_INDEX_BITS & (OBJECT_ARRAY | OBJECT_INLINE_STORAGE | VALUE_VEC_INTEGRITY_BITS) == 0
        && (OBJECT_ARRAY | OBJECT_INLINE_STORAGE) & VALUE_VEC_INTEGRITY_BITS == 0
);
// The auxiliary word's inline form bit is the header's inline flag at the same position, so
// `Object::storage_form` moves it without a shift.
const _: () = assert!(OBJECT_INLINE_STORAGE == crate::value_vec::INLINE_FORM);

const _: () =
    assert!(NATIVE_OBJECT_META_OFFSET + std::mem::size_of::<u32>() <= NATIVE_OBJECT_RECORD_SIZE);
const _: () = assert!(
    NATIVE_OBJECT_AUXILIARY_OFFSET + std::mem::size_of::<u32>() <= NATIVE_OBJECT_RECORD_SIZE
);
const _: () =
    assert!(NATIVE_OBJECT_PAYLOAD_OFFSET + std::mem::size_of::<u64>() <= NATIVE_OBJECT_RECORD_SIZE);
const _: () = assert!(
    NATIVE_OBJECT_EXTRAS_ARENA_START_OFFSET + std::mem::size_of::<u32>()
        <= std::mem::size_of::<ObjectExtras>()
);

const _: () = assert!(
    NATIVE_OBJECT_EXTRAS_INLINE_VALUES_OFFSET
        + INLINE_PROPERTY_COUNT * std::mem::size_of::<Value>()
        <= std::mem::size_of::<ObjectExtras>()
);

const _: () = assert!(
    NATIVE_ARRAY_ELEMENTS_OFFSET + std::mem::size_of::<super::ArrayElements>()
        <= NATIVE_ARRAY_RECORD_SIZE
);
const _: () = assert!(std::mem::size_of::<ArrayObject>() == 12);
const _: () = assert!(std::mem::size_of::<ArrayObject>() == std::mem::size_of::<Object>());
const _: () = assert!(
    NATIVE_ARRAY_ELEMENTS_OFFSET == NATIVE_ARRAY_OBJECT_OFFSET + NATIVE_OBJECT_PAYLOAD_OFFSET
);
const _: () = assert!(
    NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET + std::mem::size_of::<super::ArrayElements>()
        <= std::mem::size_of::<ObjectExtras>()
);

use crate::staged::object_extras::ObjectExtrasHead;

/// An object is its header word and one payload word.
const _: () = assert!(std::mem::size_of::<Object>() == 12);
/// The payload word holds every inline slot as a narrow value.
const _: () = assert!(INLINE_PROPERTY_COUNT * u32::BITS as usize == u64::BITS as usize);

// Size pins. The record is 32 bytes: parent, slots and scope are one word each, and the u32
// `function` leaves 4 bytes of padding to the 8-byte alignment. Dropping `function` from the
// record would make it 24 bytes. A dense slot storage of `n` slots is `24 + 8n` bytes: a
// 16-byte prefix, the 8-byte header, then the slots. A change to any of these is a deliberate
// memory-layout change.
const _: () = assert!(std::mem::size_of::<EnvironmentRecord>() == 32);
const _: () = assert!(std::mem::size_of::<EnvironmentSlots>() == std::mem::size_of::<usize>());
const _: () = assert!(std::mem::size_of::<EnvironmentScopeRef>() == std::mem::size_of::<usize>());

const _: () = assert!(align_of::<EnvironmentScope>() > INLINE_SCOPE_TAG);

const _: () = assert!(size_of::<FunctionRecord>() == 32);
