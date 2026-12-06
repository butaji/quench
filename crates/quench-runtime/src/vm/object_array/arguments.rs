//! The reads of an arguments object's own `length` and elements, past its parameter mapping.
use super::*;

impl Vm {
    /// The own data `length` of an arguments object that keeps the layout it was made with
    /// (a realm's `ArgumentsObjectTemplate` shape, which fixes the property, its attributes
    /// and its slot); `None` for any other value or layout.
    pub fn arguments_object_length(&self, target: Value) -> Option<Value> {
        let object = self.core.heap.object(target)?;
        if !self.core.heap.array(target)?.is_arguments_object() {
            return None;
        }
        let shape = object.shape();
        [true, false].into_iter().find_map(|expose_callee| {
            let template = self
                .realm
                .intrinsics
                .arguments_objects
                .get(&(self.core.realm.globals, expose_callee))?;
            (self.core.heap.object(template.anchor)?.shape() == shape)
                .then(|| self.core.heap.property_get(object, template.length_slot))
                .flatten()
        })
    }
}
