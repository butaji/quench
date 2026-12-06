//! Object static builtins: class fields.

use super::*;

impl Vm {
    /// CreateDataPropertyOrThrow of a class field adds an ordinary data property and nothing
    /// else when the target is an extensible ordinary object (not a Proxy, array, arguments
    /// or other exotic object) that lacks the key and the key is no array index.
    pub(in crate::vm) fn class_field_is_plain_add(&self, target: Value, key: PropertyKey) -> bool {
        let index_key = match key {
            PropertyKey::String(atom) => self.atom_class(atom).contains(AtomClass::ARRAY_INDEX),
            PropertyKey::Symbol(_) => false,
            PropertyKey::Private(..) => return false,
        };
        !index_key
            && self
                .class_field_define_target(target)
                .is_some_and(|shape| self.property_shape_slot(shape, key).is_none())
            && !self.object_tables.descriptors.contains_key(&(target, key))
    }

    /// The shape of `target` when it is an extensible ordinary object whose own properties
    /// are all shape properties: wrapper, error and arguments objects carry exotic or virtual
    /// own properties. A non-index descriptor kept outside a shape belongs to one of those
    /// exotic objects, and recording one clears every field cache.
    pub(in crate::vm) fn class_field_define_target(&self, target: Value) -> Option<u32> {
        let object = self.core.heap.ordinary_object(target)?;
        (object.is_extensible()
            && !object.is_arguments_object()
            && object.boxed_primitive().is_none()
            && object.stack_data().is_none()
            && !object.has_error_data())
        .then(|| object.shape())
    }

    pub fn define_class_field(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        if self.class_field_is_plain_add(target, key) {
            return self.create_shape_data_property(target, key, value, DEFAULT_DATA_ATTRIBUTES);
        }
        let target = self.core.heap.root(target);
        let value = self.core.heap.root(value);
        let outcome = (|| {
            let key = match key {
                PropertyKey::String(atom) => self.core.heap.alloc_string(self.atom_value(atom)),
                PropertyKey::Symbol(symbol) => symbol,
                PropertyKey::Private(..) => {
                    return Err(JsError::validation(
                        "private names are not public class-field keys".into(),
                    ));
                }
            };
            let target = self.core.heap.root_value(target).unwrap();
            let value = self.core.heap.root_value(value).unwrap();
            self.define_property_or_throw(p, target, key, PropertyDescriptorRecord::data(value))
        })();
        self.core.heap.release_root(value);
        self.core.heap.release_root(target);
        outcome
    }
}
