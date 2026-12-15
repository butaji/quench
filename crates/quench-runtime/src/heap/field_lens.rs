//! A heap object's field as a lens: `get` reads the slot and `put` is the object's write edge, so a put is observed by
//! the dependencies that read the field and retires them.

use super::Heap;
use crate::value::Value;
use quench_rows::optics::Lens;

/// Slot `slot` of the object `object`. Laws hold over a present, non-deleted slot of an object: a `get` of a missing
/// slot gives `undefined`, and a `put` then creates the property, which the GetPut law does not admit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldLens {
    pub object: Value,
    pub slot: quench_rows::SlotIndex,
}

impl Lens<Heap, Value> for FieldLens {
    fn get(&self, heap: &mut Heap) -> Value {
        heap.object(self.object)
            .and_then(|object| heap.property_get(object, self.slot.index()))
            .unwrap_or(Value::UNDEFINED)
    }

    /// `Heap::property_set`, the object's `Mutation` edge: the write barrier and the dependencies of the field apply.
    fn put(&self, heap: &mut Heap, value: Value) {
        heap.property_set(self.object, self.slot.index(), value);
    }
}
