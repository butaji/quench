//! Map and Set builtins: virtual fields.

use super::*;

impl Vm {
    /// A virtual field read (`AtomClass::VIRTUAL_FIELD`) of a collection or buffer view that
    /// runs no guest code: the walk from the receiver through ordinary prototypes meets no
    /// other property of the name before an accessor whose getter answers this receiver
    /// without a call (`pure_native_getter_value`: a Map's or Set's `size`, a typed array's
    /// `length`, and a typed array's or DataView's `byteLength` and `byteOffset`), wherever a
    /// prototype holds it, as primordials copy it. `None` leaves the read to the general path.
    pub fn pure_virtual_field(&self, object: Value, atom: Atom) -> Option<Value> {
        if !self
            .atom_class(atom)
            .contains(object::AtomClass::VIRTUAL_FIELD)
        {
            return None;
        }
        let key = PropertyKey::string(atom);
        let mut current = object;
        let mut data = self.virtual_field_view(object)?;
        loop {
            if data.is_module_namespace()
                || (data.has_side_descriptors()
                    && self.object_tables.descriptors.contains_key(&(current, key)))
            {
                return None;
            }
            if let Some(slot) = self.property_shape_slot(data.shape(), key) {
                let attributes = self.slot_attributes(data, slot)?;
                let getter = attributes.getter.filter(|_| attributes.accessor)?;
                return self.pure_native_getter_value(getter, object);
            }
            current = data.proto();
            if current.is_null() {
                return None;
            }
            data = self.core.heap.ordinary_object(current)?;
        }
    }

    /// The object data of a collection or buffer view, whose intrinsic accessors answer the
    /// virtual field names (`AtomClass::VIRTUAL_FIELD`); `None` for any other value.
    pub(in crate::vm) fn virtual_field_view(&self, object: Value) -> Option<&Object> {
        if self.core.heap.is_map(object) || self.core.heap.is_set(object) {
            return self.core.heap.object(object);
        }
        let cell = self.core.heap.get(object)?;
        if !cell.is_buffer_view() {
            return None;
        }
        cell.object()
    }
}
