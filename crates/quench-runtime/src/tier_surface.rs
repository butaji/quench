//! What the tier crates may name of the heap (S1.4, private internals). The heap module itself is the
//! runtime's own; a tier names only the items listed here, reads cells through `Vm::heap_reads` and
//! writes them through the `Vm` mutations of `vm::tier_queries`. Each group says why a tier needs it.

/// The layouts emitted code addresses records by: offsets, record sizes and arena tables, checked
/// against the records themselves (`staged::layout_offset_checks`).
pub use crate::heap::{
    DOUBLE_LEN, ENCODED_LEN, IN_PLACE_SLOTS_WORDS, NATIVE_ARRAY_LAYOUT,
    NATIVE_ENVIRONMENT_LAYOUT, NATIVE_FUNCTION_LAYOUT,
    NATIVE_OBJECT_LAYOUT, NATIVE_RECORD_CURSOR_LAYOUT, NATIVE_TYPED_ARRAY_LAYOUT,
    OTHERS_UNKNOWN, SMALL_STRING_ID_BASE, SMALL_STRING_ID_MASK, TYPED_ARRAYS,
    armed_proofs_address, buffer_relocations_address, index_free_chain_link,
    index_free_chain_link_address, layouts,
};

/// The for-in states' valid-flag table, at which a for-in step reads its state's flag.
pub use crate::vm::for_in_valid::base as for_in_valid_base;

/// The records a tier reads through `HeapReads` and the kinds it matches on.
pub use crate::heap::{
    ArrayObject, AwaitKind, CallSiteLocation, CallSiteName, CallSiteRecord, Cell, CellKind,
    FunctionKind, FunctionRecord, GcTraceKind, InlineObjectHeader,
    IteratorConsumer, IteratorHelper, IteratorKind, IteratorRecord, Native, Object,
    PlainPropertyStorage, PrivateBrand, PromiseState, ProtoLink, ProxyKind, RootId, StackData,
    TableTarget, TableWords, TypedArrayKind, WasmGcRecord, WeakHandle,
};

/// Environment storage, which a lane addresses in place: a storage is its run's header address
/// (`EnvironmentRuns::header_address`), or an in-place window's header, read by `EnvironmentRuns`'s
/// storage functions.
pub use crate::heap::{
    DecodedScope, EnvironmentRecord, EnvironmentRun, EnvironmentRuns, EnvironmentScope,
    EnvironmentScopeRef, ScopeView, absent_environment_storage,
};

/// Proofs and facts: what compiled code holds, the subscriptions that invalidate it, and the stores
/// that fire them.
pub use crate::heap::{
    ArrayStorageProofs, GlobalCell, GlobalFact, GlobalLayoutFact, INHERITED_FIELD_CACHE_MAX_DEPTH,
    InheritedFieldAnswer, InheritedFieldCache, LaneProofScope, PropertyStoreLayout,
    global_value_fact, note_global_write, retire_array_storage_proofs,
    record_global_layout, record_global_value, record_prototype_values, record_this_trust,
    record_typed_views, retire_this_holders,
};

/// Subscribes `code` to `stamps`, which the `record_*` functions above took (`code_dependencies::subscribe_stamps`).
pub fn subscribe_stamps(
    stamps: &[quench_rows::Stamp],
    code: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
) -> bool {
    crate::code_dependencies::subscribe_stamps(stamps, code)
}

/// Template `(layout, payload)` words for fast inline allocation of Lua `{}` arrays.
pub fn empty_one_based_array_words() -> (u64, u64) {
    ArrayObject::empty_one_based_array_words()
}
