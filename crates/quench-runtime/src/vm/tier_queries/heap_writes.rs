//! The heap writes a tier makes beyond the core set: array storage spans, the remaining allocations
//! and the environment and object stores, each the heap's own tracked mutation.

use super::*;

/// More heap writes a tier makes, each the heap's own tracked mutation.
impl Vm {
    /// The storage span and logical origin of the array `base` (`Heap::array_storage_span`).
    #[inline(always)]
    pub fn array_storage_span(
        &mut self,
        base: Value,
    ) -> Option<(std::ptr::NonNull<Value>, usize, usize, i64)> {
        self.heap.array_storage_span(base)
    }
    /// The raw double words and logical origin of the array `base` (`Heap::array_double_span`),
    /// which a tier reads and writes as f64 elements.
    #[inline(always)]
    pub fn array_double_span(
        &mut self,
        base: Value,
    ) -> Option<(std::ptr::NonNull<u64>, usize, usize, i64)> {
        self.heap.array_double_span(base)
    }
    /// Widens the elements of the array `base` to tagged values (`Heap::widen_array_elements`).
    #[inline(always)]
    pub fn widen_array_elements(&mut self, base: Value) {
        self.heap.widen_array_elements(base)
    }
    /// Proves the storage of the array `base` in `register` (`Heap::prove_array_storage`).
    #[inline(always)]
    pub fn prove_array_storage(
        &mut self,
        proofs: &mut crate::heap::ArrayStorageProofs,
        register: u16,
        base: Value,
    ) -> bool {
        self.heap.prove_array_storage(proofs, register, base)
    }
    /// Moves the inline properties of `object` to its spilled storage (`Heap::spill_inline_properties`).
    #[inline(always)]
    pub fn spill_inline_properties(&mut self, object: Value) {
        self.heap.spill_inline_properties(object)
    }
    /// A new v128 cell (`Heap::alloc_v128`).
    #[inline(always)]
    pub fn allocate_v128(&mut self, bytes: [u8; crate::wasm::V128_BYTES]) -> Value {
        self.heap.alloc_v128(bytes)
    }
    /// A new array of record `object` (`Heap::alloc_array`).
    #[inline(always)]
    pub fn allocate_array(&mut self, object: ArrayObject) -> Value {
        self.heap.alloc_array(object)
    }
    /// The writable wide view of the record array `value`'s own backing, for the loop tier's
    /// stores: its first value, its length and its capacity. `None`, which changes nothing, where
    /// the backing is shared with another owner (`ArrayElements::owner_count` is not one).
    pub fn record_array_wide_view(&mut self, value: Value) -> Option<(*mut Value, usize, usize)> {
        let (elements, arena) = self.heap.array_elements_and_arena(value)?;
        if elements.owner_count(&*arena) != 1 {
            return None;
        }
        let elements = crate::vm::index::mutable_array_elements(elements, arena);
        Some((elements.as_mut_ptr(arena), elements.len(arena), elements.capacity(&*arena)))
    }

    /// Reserves room for one more element of the dense array `array`'s own backing, a double
    /// backing keeping its kind (`ArrayElements::reserve_double`), and answers the backing's
    /// capacity before and after. `None`, which changes nothing, where the backing is shared.
    pub fn reserve_record_array_element(&mut self, array: Value) -> Option<(usize, usize)> {
        let (elements, arena) = self.heap.array_elements_and_arena(array)?;
        if elements.owner_count(&*arena) != 1 {
            return None;
        }
        if elements.is_double(&*arena) {
            let before = elements.capacity(&*arena);
            elements.reserve_double(arena, 1);
            return Some((before, elements.capacity(&*arena)));
        }
        let elements = crate::vm::index::mutable_array_elements(elements, arena);
        let before = elements.capacity(&*arena);
        elements.reserve(arena, 1);
        Some((before, elements.capacity(&*arena)))
    }

    /// A new array of `values`, copied into a run of its own, with the object of `prototype`
    /// (`Heap::alloc_array_of`), for the library's arrays built from a list of values.
    #[inline(always)]
    pub fn allocate_array_of(&mut self, prototype: Value, values: &[Value]) -> Value {
        self.heap.alloc_array_of(prototype, values)
    }
    /// The handle of `scope`, an environment's scope (`Heap::intern_scope`): shared when it names
    /// only its program, else owned by the heap until the environment dies.
    #[inline(always)]
    pub fn intern_environment_scope(
        &mut self,
        scope: crate::heap::EnvironmentScope,
    ) -> crate::heap::EnvironmentScopeRef {
        self.heap.intern_scope(scope)
    }

    /// A new array of record `object` holding a copy of `values` in a run of the element arena
    /// (`Heap::alloc_new_array`).
    #[inline(always)]
    pub fn allocate_new_array(&mut self, object: crate::heap::Object, values: impl AsRef<[Value]>) -> Value {
        let elements = crate::heap::ArrayElements::from_slice(&mut self.heap.element_arena, values.as_ref());
        self.heap.alloc_new_array(object, elements)
    }
    /// A new environment and the header address of its slots' storage (`Heap::alloc_environment`).
    #[inline(always)]
    pub fn allocate_environment(
        &mut self,
        parent: Value,
        function: u32,
        slots: crate::heap::EnvironmentRun,
        scope: crate::heap::EnvironmentScopeRef,
    ) -> (Value, *const usize) {
        let (environment, run) = self.heap.alloc_environment(parent, function, slots, scope);
        (environment, self.heap.environment_runs.header_address(run))
    }

    /// Links `child`'s run to `parent`'s for the current collection (`Heap::link_environment_runs`).
    #[inline(always)]
    pub fn link_environment_runs(&mut self, child: Value, parent: Value) {
        self.heap.link_environment_runs(child, parent);
    }

    /// A new run of the `len` slots a window's `captured` locals (`values`) hold, the rest `DELETED`
    /// (`EnvironmentRuns::from_captured`).
    ///
    /// # Safety
    /// As `EnvironmentRuns::from_captured`: `values` holds a readable value at each captured index.
    #[inline(always)]
    pub unsafe fn captured_environment_run(
        &mut self,
        len: usize,
        captured: u64,
        values: *const Value,
    ) -> crate::heap::EnvironmentRun {
        // SAFETY: as the caller guarantees.
        unsafe { self.heap.environment_runs.from_captured(len, captured, values) }
    }
    /// A new object of a construct plan's inline layout (`Heap::alloc_planned_inline`).
    #[inline(always)]
    pub fn allocate_planned_inline(
        &mut self,
        header: crate::heap::InlineObjectHeader,
        prototype: Value,
        inline: [Value; crate::value_vec::INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> Value {
        self.heap
            .alloc_planned_inline(header, prototype, inline, len)
    }
    /// `allocate_planned_inline` where the nursery has room, else none (`Heap::alloc_planned_inline_quick`).
    #[inline(always)]
    pub fn allocate_planned_inline_quick(
        &mut self,
        header: crate::heap::InlineObjectHeader,
        inline: [Value; crate::value_vec::INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> Option<Value> {
        self.heap.alloc_planned_inline_quick(header, inline, len)
    }
    /// The record of the environment `value`, for a store (`Heap::environment_mut`).
    #[inline(always)]
    pub fn environment_mut(&mut self, value: Value) -> Option<&mut EnvironmentRecord> {
        self.heap.environment_mut(value)
    }
    /// Logs `owner` for a reference-capable field store it admits (`Heap::log_self_store`).
    #[inline(always)]
    pub fn log_self_store(&mut self, owner: Value) -> Option<()> {
        self.heap.log_self_store(owner)
    }
    /// Records the window depth of an `arguments` object (`Heap::set_arguments_window_depth`).
    #[inline]
    pub fn set_arguments_window_depth(&mut self, arguments: Value, depth: usize) {
        self.heap.set_arguments_window_depth(arguments, depth)
    }
    /// Sets whether the object `value` is extensible (`Heap::set_object_extensible`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_object_extensible(&mut self, value: Value, extensible: bool) -> Option<()> {
        self.heap.set_object_extensible(value, extensible)
    }
    /// Makes the object `value` a module namespace with `bindings` (`Heap::make_module_namespace`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn make_module_namespace(
        &mut self,
        value: Value,
        bindings: Vec<(crate::bytecode::Atom, crate::vm::program_store::ProgramId, u16)>,
    ) -> Option<()> {
        self.heap.make_module_namespace(value, bindings)
    }
    /// Charges `bytes` of payload growth to the collector's pacing (`Heap::charge_payload_growth`).
    #[inline(always)]
    pub fn charge_payload_growth(&mut self, bytes: usize) {
        self.heap.charge_payload_growth(bytes)
    }
    /// Visits every Wasm table's elements for a store (`Heap::for_each_wasm_table_mut`).
    #[inline(always)]
    pub fn for_each_wasm_table_mut(
        &mut self,
        visit: impl FnMut(&mut crate::heap::WasmTableElements),
    ) {
        self.heap.for_each_wasm_table_mut(visit)
    }
}
