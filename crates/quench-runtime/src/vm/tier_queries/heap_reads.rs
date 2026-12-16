//! The shared, read-only heap view a tier reads through (`Vm::heap_reads`): every query is the heap's own,
//! and no method writes.

use super::*;
use crate::heap::{ArrayElements, ArrayObject, EnvironmentScopeRef, MemoryPolicy, ScopeView, WasmGcRecord};
use crate::vm::wtf16::Units;

/// A shared, read-only view of the heap (`Vm::heap_reads`). Each query is the heap's own; there is no
/// method that writes, so a tier holding one cannot change a cell behind an invalidation.
#[derive(Clone, Copy)]
pub struct HeapReads<'a>(pub(super) &'a Heap);

impl<'a> HeapReads<'a> {
    /// The view of `heap`, for the runtime's own readers.
    #[inline]
    pub(crate) fn of(heap: &'a Heap) -> Self {
        Self(heap)
    }
}

impl HeapReads<'_> {
    /// The read stage of this heap's arenas (`Concrete::reading`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn reading_stage(self) -> crate::staged::Concrete<crate::staged::Arenas> {
        crate::staged::Concrete::reading(self.0)
    }
}

macro_rules! heap_reads {
    ($($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
        impl<'a> HeapReads<'a> {
            $($(#[$doc])* #[inline(always)] pub fn $name(self, $($arg: $ty),*) -> $ret { self.0.$name($($arg),*) })*
        }
    };
}

heap_reads! {
    /// Property `slot` of `object` (`Heap::property_get`).
    fn property_get(object: &Object, slot: usize) -> Option<Value>;
    /// The store-watch word compiled code compares (`Heap::store_watch_word`).
    fn store_watch_word() -> usize;
    /// The weight allocated since the last collection (`Heap::allocated_weight`).
    fn allocated_weight() -> usize;
    /// An object held as a record (`Heap::record_object_value`).
    fn record_object_value(value: Value) -> Option<&'a Object>;
    /// The array record arena's base (`Heap::array_record_base`).
    fn array_record_base() -> Option<*const ArrayObject>;
    /// The Map and Set record arena's base (`Heap::collection_record_base`).
    fn collection_record_base() -> Option<*const u8>;
    /// The string record range's base (`Heap::string_record_base`).
    fn string_record_base() -> Option<*const u8>;
    /// The iterator record arena's base (`Heap::iterator_record_base`).
    fn iterator_record_base() -> Option<*const crate::heap::IteratorRecord>;
    /// The function record arena's base (`Heap::function_record_base`).
    fn function_record_base() -> Option<*const FunctionRecord>;
    /// The Latin-1 and wide unit arenas' bases native code reads a string's units by (`Heap::string_unit_bases`).
    fn string_unit_bases() -> Option<(u64, u64)>;
    /// The one-unit ASCII strings' base (`Heap::ascii_unit_strings_base`).
    fn ascii_unit_strings_base() -> Option<*const Value>;
    /// The native object allocation cursor (`Heap::native_object_cursor`).
    fn native_object_cursor() -> usize;
    /// The native array allocation cursor (`Heap::native_array_cursor`).
    fn native_array_cursor() -> usize;
    /// The native objects' mark blocks (`Heap::native_object_mark_blocks`).
    fn native_object_mark_blocks() -> (*const u8, usize);
    /// The native functions' mark blocks (`Heap::native_function_mark_blocks`).
    fn native_function_mark_blocks() -> (*const u8, usize);
    /// The native arrays' mark blocks (`Heap::native_array_mark_blocks`).
    fn native_array_mark_blocks() -> (*const u8, usize);
    /// The shapes of function objects (`Heap::function_shapes`).
    fn function_shapes() -> crate::bitset::BitSet;
    /// An iterator's record (`Heap::iterator`).
    fn iterator(value: Value) -> Option<&'a crate::heap::IteratorRecord>;
    /// An iterator's generator record (`Heap::iterator_generator`).
    fn iterator_generator(value: Value) -> Option<&'a crate::vm::activation::GeneratorRecord>;
    /// An async function's await state (`Heap::await_state`).
    fn await_state(value: Value) -> Option<&'a crate::heap::AwaitState>;
    /// Whether `value` is a Set (`Heap::is_set`).
    fn is_set(value: Value) -> bool;
    /// A Set's entries (`Heap::set_entries`).
    fn set_entries(value: Value) -> Option<crate::heap::EntriesView<'a, Value>>;
    /// Whether `value` is a symbol (`Heap::is_symbol`).
    fn is_symbol(value: Value) -> bool;
    /// A v128 cell's bytes (`Heap::v128`).
    fn v128(value: Value) -> Option<[u8; crate::wasm::V128_BYTES]>;
    /// The object part of a function receiver (`Heap::function_receiver`).
    fn function_receiver(value: Value) -> Option<&'a Object>;
    /// The object part of an array, function or builtin receiver (`Heap::held_other_receiver`).
    fn held_other_receiver(value: Value) -> Option<&'a Object>;
    /// Whether storing `stored` into the array `base` in place needs no store log (`Heap::array_store_unlogged`).
    fn array_store_unlogged(base: Value, stored: Value) -> bool;
    /// Whether `value` is a function (`Heap::is_function_value`).
    fn is_function_value(value: Value) -> bool;
    /// An iterator's record (`Heap::iterator`) is listed above; a Map test (`Heap::is_map`).
    fn is_map(value: Value) -> bool;
    /// The cell of a heap value (`Heap::get`).
    fn get(value: Value) -> Option<&'a Cell>;
    /// An object's record (`Heap::object`).
    fn object(value: Value) -> Option<&'a Object>;
    /// An ordinary object's record (`Heap::ordinary_object`).
    fn ordinary_object(value: Value) -> Option<&'a Object>;
    /// An object held in the record arena (`Heap::object_record`).
    fn object_record(value: Value) -> Option<&'a Object>;
    /// The record of arena id `record_id` (`Heap::object_record_by_id`).
    fn object_record_by_id(record_id: u32) -> &'a Object;
    /// The record arena's base, for a tier that addresses records in place (`Heap::object_record_base`).
    fn object_record_base() -> Option<*const Object>;
    /// The extras arena's record base (`Heap::extras_record_base`).
    fn extras_record_base() -> *const crate::heap::extras_arena::ExtrasRecord;
    /// The element arena's run base (`Heap::element_run_base`).
    fn element_run_base() -> *const u64;
    /// The environment arena's run base (`Heap::environment_run_base`).
    fn environment_run_base() -> *const u64;
    /// The header address of an environment run (`Heap::environment_header_address`).
    fn environment_header_address(run: crate::heap::EnvironmentRun) -> *const usize;
    /// The native property values (`Heap::native_property_values`).
    fn native_property_values() -> (*const Value, usize);
    /// A string's contents (`Heap::string`).
    fn string(value: Value) -> Option<JsString>;
    /// Whether `value` is a heap string (`Heap::is_string`).
    fn is_string(value: Value) -> bool;
    /// An environment's record (`Heap::environment`).
    fn environment(value: Value) -> Option<&'a EnvironmentRecord>;
    /// An environment reachable from a closure (`Heap::reachable_environment`).
    fn reachable_environment(value: Value) -> Option<&'a EnvironmentRecord>;
    /// The scope an environment record names (`Heap::scope_view`).
    fn scope_view(scope: EnvironmentScopeRef) -> ScopeView<'a>;
    /// An environment slot's value (`Heap::environment_slot`).
    fn environment_slot(environment: Value, slot: usize) -> Option<Value>;
    /// The header address of the storage `environment` names (`Heap::environment_storage`).
    fn environment_storage(environment: Value) -> Option<*const usize>;
    /// The number of slots `environment` holds, sparse or not (`EnvironmentRuns::len`).
    fn environment_slot_count(environment: Value) -> Option<usize>;
    /// The header address of run `run`, where it is dense (`Heap::dense_environment_storage`).
    fn dense_environment_storage(run: crate::heap::EnvironmentRun) -> Option<*const usize>;
    /// An array's record (`Heap::array`).
    fn array(value: Value) -> Option<&'a ArrayObject>;
    /// A record array (`Heap::record_array`).
    fn record_array(value: Value) -> Option<&'a ArrayObject>;
    /// An array's elements (`Heap::array_elements`).
    fn array_elements(value: Value) -> Option<&'a ArrayElements>;
    fn array_values(value: Value) -> Option<Vec<Value>>;
    fn element_arena() -> &'a crate::heap::ElementArena;
    fn extras_arena() -> &'a crate::heap::extras_arena::ExtrasArena;
    /// The memory policy (`Heap::memory_policy`).
    fn memory_policy() -> MemoryPolicy;
    /// The collection epoch (`Heap::collection_epoch`).
    fn collection_epoch() -> u64;
    /// The native layout epoch (`Heap::native_layout_epoch`).
    fn native_layout_epoch() -> u64;
    /// Whether slot representations are tracked (`Heap::tracks_slot_representations`).
    fn tracks_slot_representations() -> bool;
    /// The typed view directory (`Heap::typed_view_directory`).
    fn typed_view_directory() -> (*const usize, usize);
    /// The Wasm GC record arena's base (`Heap::wasm_gc_record_base`).
    fn wasm_gc_record_base() -> Option<*const WasmGcRecord>;
    /// Whether the object `value` is an arguments object (`Heap::object_is_arguments`).
    fn object_is_arguments(value: Value) -> bool;
    /// Whether the object `value` is a module namespace (`Heap::object_is_module_namespace`).
    fn object_is_module_namespace(value: Value) -> bool;
    /// Whether the object `value` is extensible (`Heap::object_is_extensible`).
    fn object_is_extensible(value: Value) -> bool;
}

impl<'a> HeapReads<'a> {
    /// Whether the array or object `value` keeps ordinary elements (`Heap::holds_ordinary_elements`): the
    /// proof an element store row is made on.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn holds_ordinary_elements(self, value: Value) -> bool {
        self.0.holds_ordinary_elements(value)
    }

    /// The dense element count of the array `value` names (`ArrayObject::element_len`), for
    /// the lane's array steps.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_element_len(self, value: Value) -> Option<usize> {
        let (extras, arena) = (&self.0.extras_arena, &self.0.element_arena);
        self.0.record_array(value).map(|array| array.element_len(extras, arena))
    }

    /// The element at `slot` of the array `value` names (`ArrayObject::element_at`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_element_at(self, value: Value, slot: usize) -> Option<Value> {
        let (extras, arena) = (&self.0.extras_arena, &self.0.element_arena);
        self.0.record_array(value)?.element_at(slot, extras, arena)
    }

    /// The owners of the backing of the array `value` names (`ArrayElements::owner_count`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_owner_count(self, value: Value) -> Option<usize> {
        let (extras, arena) = (&self.0.extras_arena, &self.0.element_arena);
        let elements = self.0.record_array(value)?.elements(extras);
        Some(elements.owner_count(arena))
    }

    /// Whether the backing of the array `value` names holds raw doubles (`ArrayElements::is_double`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_is_double(self, value: Value) -> bool {
        let (extras, arena) = (&self.0.extras_arena, &self.0.element_arena);
        self.0
            .record_array(value)
            .is_some_and(|array| array.elements(extras).is_double(arena))
    }

    /// The raw doubles of the array `value` names, when its backing holds only doubles
    /// (`ArrayElements::packed_double_values`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_packed_doubles(self, value: Value) -> Option<&'a [f64]> {
        let (extras, arena) = (&self.0.extras_arena, &self.0.element_arena);
        self.0.record_array(value)?.elements(extras).packed_double_values(arena)
    }

    /// The values of the array `value` names, borrowed where its backing holds wide values
    /// (`ArrayElements::values_cow`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_values_cow(self, value: Value) -> Option<std::borrow::Cow<'a, [Value]>> {
        let arena = &self.0.element_arena;
        self.0.array_elements(value).map(|elements| elements.values_cow(arena))
    }

    /// The wide values of the array `value` names (`ArrayElements::wide_values`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_wide_values(self, value: Value) -> Option<&'a [Value]> {
        let (extras, arena) = (&self.0.extras_arena, &self.0.element_arena);
        self.0.record_array(value)?.elements(extras).wide_values(arena)
    }
}

impl<'a> HeapReads<'a> {
    /// Property `slot` of `object` by its shape (`Heap::property_get_shaped`).
    ///
    /// # Safety
    /// As `Heap::property_get_shaped`: `slot` lies within the object's shape.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn property_get_shaped(self, object: &Object, slot: usize) -> Option<Value> {
        unsafe { self.0.property_get_shaped(object, slot) }
    }

    /// The string of record `record_id` (`Heap::string_record_by_id`).
    ///
    /// # Safety
    /// As `Heap::string_record_by_id`: `record_id` names a live string record.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn string_record_by_id(self, record_id: u32) -> JsString {
        unsafe { self.0.string_record_by_id(record_id) }
    }

    /// The units of the string `record_id` names, borrowed from its arena (`Heap::record_units`).
    ///
    /// # Safety
    /// As `Heap::record_units`: `record_id` names a live string retained by a reachable Value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn string_units_by_id(self, record_id: u32) -> Units<'a> {
        unsafe { self.0.record_units(record_id) }
    }
}
