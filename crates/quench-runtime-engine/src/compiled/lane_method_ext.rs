//! The lane method's compiled-tier extensions: publishing compiled code, the lane method and exit methods, and the lane's VM entry.

use super::*;

/// Publishes compiled `code` of a region lowered with `body_signature_in_lane` to executable
/// memory, and its entry.
pub(super) fn publish_body(code: &[u8]) -> Option<(CodeMemory, BodyEntry)> {
    let memory = publish_code(code)?;
    // SAFETY: callers lower the region with `body_signature_in_lane`.
    let entry = unsafe { std::mem::transmute::<*mut u8, BodyEntry>(memory.pointer()) };
    Some((memory, entry))
}

/// `code` in executable memory, named for the profiler.
pub(super) fn publish_code(code: &[u8]) -> Option<CodeMemory> {
    let memory = CodeMemory::new(code)?;
    write_perf_map(
        "js-native",
        memory.pointer() as usize,
        code,
        &[(0, code.len(), memory.pointer() as usize)],
    );
    Some(memory)
}
#[quench_macros::ext(CompiledVm2)]
impl Vm {
    /// Room for one more element of `array` (a dense array, `dense_array_length`, whose
    /// backing it owns alone and no prototype of which holds an index), so that OrdinarySet
    /// of the index at its length defines a plain element in place: the backing grows when
    /// full, storing, calling and collecting nothing. The answer, the room the backing holds,
    /// bounds the lengths an `i32` index reaches (`MAX_INDEXED_LENGTH`). `None` for any other
    /// array, and where collection is due, before or after a growth: the store leaves for
    /// the VM, which collects at its safepoint.
    pub(super) fn reserve_native_array_append(&mut self, array: Value) -> Option<usize> {
        if self.collection_due() {
            return None;
        }
        let length = self.dense_array_length(array)?;
        if length >= osr_loop::MAX_INDEXED_LENGTH || !self.prototypes_hold_no_index(array) {
            return None;
        }
        // A Number store logs nothing.
        let elements = self
            .record_array_store_mut_unlogged(array, Value::integer(0))?
            .elements_mut();
        if elements.owner_count() != 1 {
            return None;
        }
        // A double backing keeps its kind (`ArrayElements::reserve_double`).
        let (before, room) = if elements.is_double() {
            let before = elements.capacity();
            elements.reserve_double(1);
            (before, elements.capacity())
        } else {
            let elements = quench_runtime::vm::index::mutable_array_elements(elements);
            let before = elements.capacity();
            elements.reserve(1);
            (before, elements.capacity())
        };
        self.charge_payload_growth((room - before) * size_of::<Value>());
        (!self.collection_due()).then_some(room.min(osr_loop::MAX_INDEXED_LENGTH))
    }
}
