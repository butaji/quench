//! Vm object array: the `length` of an array, defined and shrunk.

use super::*;

impl Vm {
    pub(in crate::vm) fn define_array_length(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<bool, JsError> {
        let target_root = self.core.heap.root(target);
        let descriptor = super::property_definition::RootedPropertyDescriptor::new(
            &mut self.core.heap,
            descriptor,
        );
        let outcome = self.define_array_length_rooted(p, target, target_root, &descriptor);
        descriptor.release(&mut self.core.heap);
        self.core.heap.release_root(target_root);
        outcome
    }

    /// `define_array_length` with the array and its descriptor rooted: the length is validated and
    /// applied, and the elements past it are removed.
    fn define_array_length_rooted(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        target_root: crate::heap::RootId,
        descriptor: &super::property_definition::RootedPropertyDescriptor,
    ) -> Result<bool, JsError> {
        if !self.core.heap.array(target).is_some() {
            return Err(self.type_error(p, "array receiver is not array".into()));
        }
        let requested_len = self.requested_array_length(p, descriptor)?;
        let descriptor = descriptor.resolve(&self.core.heap);
        let target = self.core.heap.root_value(target_root).unwrap();
        if length_descriptor_refused(&descriptor) {
            return Ok(false);
        }
        let current_len = self.own_array_length(target).expect("array length owner");
        let current_writable = self
            .property_attributes(target, PropertyKey::string(self.atom_state.length_atom))
            .expect("array length has attributes")
            .writable;
        let next_len = requested_len.unwrap_or(current_len);
        let writable = descriptor.writable.unwrap_or(current_writable);
        if !current_writable && (next_len != current_len || writable) {
            return Ok(false);
        }
        if next_len < current_len
            && !self.shrink_array_elements(target, next_len, current_len, writable)
        {
            return Ok(false);
        }
        self.apply_array_length(target, next_len, writable);
        Ok(true)
    }

    /// Sets the length of `target` to `next_len`, its `length` attribute `writable`.
    fn apply_array_length(&mut self, target: Value, next_len: usize, writable: bool) {
        self.core.heap.sparse_set_length(target, next_len);
        self.insert_descriptor(
            target,
            PropertyKey::string(self.atom_state.length_atom),
            PropertyAttributes {
                writable,
                ..ARRAY_LENGTH_ATTRIBUTES
            },
        );
    }

    /// The length a `length` descriptor of the rooted `descriptor` requests, `None` where it sets
    /// no value. A value that is not an unsigned 32-bit integer is a range error.
    fn requested_array_length(
        &mut self,
        p: &ResidualProgram,
        descriptor: &super::property_definition::RootedPropertyDescriptor,
    ) -> Result<Option<usize>, JsError> {
        let descriptor_value = descriptor.resolve(&self.core.heap).value;
        let Some(value) = descriptor_value else {
            return Ok(None);
        };
        let uint32 = crate::value::number_to_u32(self.to_number(p, value)?);
        let value = descriptor.resolve(&self.core.heap).value.unwrap();
        let number_len = self.to_number(p, value)?;
        if number_len != f64::from(uint32) {
            return Err(self.range_error(p, "invalid array length".into()));
        }
        Ok(Some(uint32 as usize))
    }

    /// Removes the elements of `target` from `next_len` up to `current_len` for a shorter length.
    /// `false` where a non-configurable element stops the removal, which then keeps the elements
    /// up to it.
    fn shrink_array_elements(
        &mut self,
        target: Value,
        next_len: usize,
        current_len: usize,
        writable: bool,
    ) -> bool {
        let tail = self.array_descriptors_from(target, next_len, current_len);
        let blocked_index = tail
            .iter()
            .filter(|(_, _, attributes)| !attributes.configurable)
            .map(|(_, index, _)| *index)
            .max();
        if let Some(blocked_index) = blocked_index {
            self.truncate_at_blocked_index(target, &tail, blocked_index, writable);
            return false;
        }
        if let Some(elements) = self.core.heap.array_elements_mut(target) {
            elements.make_mut().truncate(next_len);
        }
        for (atom, _, _) in &tail {
            self.object_tables
                .descriptors
                .remove(&(target, PropertyKey::string(*atom)));
        }
        true
    }

    /// The part of a shrinking `length` that a non-configurable element at `blocked_index` allows:
    /// the elements up to it are kept, with the length after them, and a read-only length stays so.
    fn truncate_at_blocked_index(
        &mut self,
        target: Value,
        tail: &[(Atom, usize, PropertyAttributes)],
        blocked_index: usize,
        writable: bool,
    ) {
        let partial_len = blocked_index + 1;
        if let Some(elements) = self.core.heap.array_elements_mut(target) {
            elements.make_mut().truncate(partial_len);
        }
        self.core.heap.sparse_set_length(target, partial_len);
        for (atom, index, _) in tail {
            if *index > blocked_index {
                self.object_tables
                    .descriptors
                    .remove(&(target, PropertyKey::string(*atom)));
            }
        }
        if !writable {
            self.insert_descriptor(
                target,
                PropertyKey::string(self.atom_state.length_atom),
                PropertyAttributes {
                    writable: false,
                    ..ARRAY_LENGTH_ATTRIBUTES
                },
            );
        }
    }
}

/// Whether a descriptor for `length` asks for what an array's length never takes: an accessor, or
/// a configurable or enumerable attribute.
fn length_descriptor_refused(descriptor: &PropertyDescriptorRecord) -> bool {
    descriptor.has_accessor_fields()
        || descriptor.configurable.is_some_and(|value| value)
        || descriptor.enumerable.is_some_and(|value| value)
}
