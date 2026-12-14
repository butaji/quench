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
    /// A new array of record `object` holding `values` (`Heap::alloc_new_array`).
    #[inline(always)]
    pub fn allocate_new_array(&mut self, object: crate::heap::Object, values: impl AsRef<[Value]>) -> Value {
        self.heap.alloc_new_array(object, values)
    }
    /// A new environment and its slots' storage (`Heap::alloc_environment`).
    #[inline(always)]
    pub fn allocate_environment(
        &mut self,
        parent: Value,
        function: u32,
        slots: crate::heap::EnvironmentSlots,
        scope: crate::heap::EnvironmentScopeRef,
    ) -> (Value, *const crate::heap::EnvironmentSlots) {
        self.heap.alloc_environment(parent, function, slots, scope)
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
