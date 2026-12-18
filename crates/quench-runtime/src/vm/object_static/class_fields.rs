//! Object static builtins: class fields.

use super::*;
use crate::api::DescriptorFields;
use quench_edge::ShapeId;

impl Vm {
    /// The shape of `target` when it is an extensible ordinary object whose own properties
    /// are all shape properties: wrapper, error and arguments objects carry exotic or virtual
    /// own properties. A non-index descriptor kept outside a shape belongs to one of those
    /// exotic objects, and recording one clears every field cache.
    pub(in crate::vm) fn ordinary_define_shape(&self, target: Value) -> Option<ShapeId> {
        self.extensible_definition_shape(self.heap.ordinary_object(target)?)
    }

    /// A direct function also has ordinary slots, but only for keys proved
    /// by `vacant_named_key`. A field cache cannot use this weaker proof.
    pub(in crate::vm) fn uncached_define_shape(&self, target: Value) -> Option<ShapeId> {
        let object = match self.heap.function(target) {
            Some(function) => &function.object,
            None => self.heap.ordinary_object(target)?,
        };
        self.extensible_definition_shape(object)
    }

    fn extensible_definition_shape(&self, object: &Object) -> Option<ShapeId> {
        let extras = self.heap.extras_arena();
        (object.admits_cached_add(extras)
            && object.boxed_primitive(extras).is_none()
            && object.stack_data(extras).is_none()
            && !object.has_error_data(extras))
        .then(|| object.shape())
    }

    pub fn define_class_field(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        if let Some(slot) = self.vacant_property(target, key) {
            slot.data(value, DEFAULT_DATA_ATTRIBUTES);
            return Ok(());
        }
        self.define_class_field_slow(p, target, key, value)
    }

    pub(in crate::vm) fn define_class_field_slow(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        // Materializing an atom runs no guest code. The definition roots every
        // operand before a trap, conversion or initializer can collect.
        let key = match key {
            PropertyKey::String(atom) => self.atom_string(atom),
            PropertyKey::Symbol(symbol) => symbol,
            PropertyKey::Private(..) => {
                return Err(JsError::validation(
                    "private names are not public class-field keys".into(),
                ));
            }
        };
        self.define_property_or_throw(p, target, key, DescriptorFields::data(value))
    }
}
