use super::{
    ArrayObject, AwaitState, Cell, CollectionStorage, EnvironmentBindings, EnvironmentRecord,
    EnvironmentSlotState, EnvironmentSlots, FunctionRecord, Heap, IteratorRecord, Object,
    PromiseCell,
};
use crate::bytecode::Atom;
use crate::value::{HeapReference, Value};
use crate::value_vec::ValueArena;
use std::collections::HashSet;

mod array_element_access;
mod environment_slots;
mod iterator_promise_function;
mod native_marking;
mod object_record_lookup;
mod raw_getters;

mod collections;
mod function_shapes;
mod remembered;
mod slot_types;
mod subscribe;

impl Heap {
    /// Offset of the property allocator header within this heap. Bind native
    /// readers from the live VM's raw pointer, so later mutable VM callouts
    /// reborrow the same allocation provenance rather than a shared header view.
    pub const PROPERTY_BUFFER_OFFSET: usize =
        std::mem::offset_of!(Self, properties) + crate::value_vec::ValueArena::BUFFER_OFFSET;
}

/// Widens a direct object's narrow run (`value_vec::NARROW_FORM`) before a general mutable
/// borrow hands it out: its writers (`ValueArena::set`, `push`, extras) take wide values only.
/// The exact-shape stores (`store_exact_slot`) keep a narrow run narrow.
#[inline(always)]
pub(super) fn widen_narrow_run(object: &mut super::Object, properties: &mut ValueArena) {
    let vector = object.properties();
    if vector.is_narrow() {
        widen_narrow_run_cold(object, properties, vector);
    }
}

#[inline(never)]
#[cold]
fn widen_narrow_run_cold(
    object: &mut super::Object,
    properties: &mut ValueArena,
    vector: crate::value_vec::ValueVec,
) {
    let wide = properties.widen(vector);
    object.set_properties(wide, properties);
}
