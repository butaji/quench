//! The plain `[[Set]]` of a string key along a chain of ordinary objects: the walk proves
//! where the write lands, and that proof is the write's only lookup. The plain `[[Delete]]`
//! of a string key on one such object, decided by its shape alone.

use super::super::{Atom, Object, PropertyKey, Value, Vm};

/// Where a plain `[[Set]]` lands, as the chain walk proved it.
enum PlainWriteTarget {
    /// The receiver's own writable data property at `slot`, holding `old`.
    Own { slot: usize, old: Value },
    /// An add to the receiver: the receiver itself holds no slot for the key.
    Create,
    /// Fallback add through `set_shape_property` if an own slot held a hole.
    Add,
}

impl Vm {
    fn plain_write_object(&self, object: Value, key: PropertyKey) -> Option<&Object> {
        if let Some(data) = self.heap.ordinary_object(object) {
            return Some(data);
        }
        if let PropertyKey::String(atom) = key
            && self.plain_named_key(atom)
            && self.heap.array(object).is_some()
        {
            return self.heap.object(object);
        }
        None
    }

    /// The chain walk of `set_plain_named_property` for a key the caller admitted: `None` for
    /// a global, exotic, namespace or non-extensible object on the chain, a side-table
    /// descriptor of the key, or an accessor or read-only property deciding the write.
    fn plain_write_target(&self, object: Value, key: PropertyKey) -> Option<PlainWriteTarget> {
        // A global object's bindings carry declaration state beside its shape.
        if self.is_global_object(object) {
            return None;
        }
        let mut current = object;
        loop {
            let data = self.plain_write_object(current, key)?;
            if self.plain_write_refused(current, data, key) {
                return None;
            }
            if let Some(slot) = self.property_shape_slot(data.shape(), key) {
                let attributes = self.slot_attributes(data, slot)?;
                if attributes.accessor || !attributes.writable {
                    return None;
                }
                return Some(if current == object {
                    match self.heap.property_get(data, slot) {
                        Some(old) => PlainWriteTarget::Own { slot, old },
                        None => PlainWriteTarget::Add,
                    }
                } else {
                    PlainWriteTarget::Create
                });
            }
            current = data.proto();
            if current.is_null() {
                return Some(PlainWriteTarget::Create);
            }
        }
    }

    /// Whether `object` on a plain write's chain leaves the write to the general path.
    fn plain_write_refused(&self, object: Value, data: &Object, key: PropertyKey) -> bool {
        !data.is_extensible()
            || data.is_module_namespace()
            || data.deferred_module().is_some()
            || (self.atom.meta_hooks.newindex_installed && data.has_meta_descriptor())
            || matches!(key, PropertyKey::String(atom) if data.is_meta_descriptor() && self.is_meta_hook_write_atom(atom))
            || (data.has_side_descriptors() && self.descriptors.contains_key(&(object, key)))
    }

    /// Overwrites `object`'s data property `key` at `slot`, proved writable, read as `old`.
    pub(in crate::vm) fn write_shape_slot(
        &mut self,
        object: Value,
        key: PropertyKey,
        slot: usize,
        old: Option<Value>,
        value: Value,
    ) {
        let invalidates_method =
            self.is_function(value) || old.is_some_and(|old| self.is_function(old));
        self.heap.property_set(object, slot, value);
        if invalidates_method {
            self.invalidate_method_caches_for_key(key);
        }
        self.note_meta_descriptor_write(object, key);
    }

    fn object_has_lookup_index(&self, object: Value) -> bool {
        self.object_data(object).is_some_and(|data| {
            self.shapes[data.shape() as usize]
                .lookup_index
                .get()
                .is_some()
        })
    }

    /// The store of `set_plain_named_property` for a key the caller admitted. `record_add`
    /// remembers an add for `keyed_add_hit` to replay.
    pub fn set_plain_key_property(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
        record_add: bool,
    ) -> Option<()> {
        let key = PropertyKey::string(atom);
        let create = match self.plain_write_target(object, key)? {
            PlainWriteTarget::Own { slot, old } => {
                self.write_shape_slot(object, key, slot, Some(old), value);
                return Some(());
            }
            PlainWriteTarget::Create => true,
            PlainWriteTarget::Add => false,
        };
        let guard = record_add
            .then(|| self.keyed_add_guard(object, atom))
            .flatten();
        if create {
            self.create_shape_property(object, key, value).ok()?;
        } else {
            self.set_shape_property(object, key, value).ok()?;
        }
        if let Some((shape, guard)) = guard {
            self.record_keyed_add(object, atom, shape, guard);
        }
        Some(())
    }

    /// A keyed `[[Set]]` of a string naming an existing atom, made as
    /// `set_plain_named_property` makes the named one; `false` leaves the write, and any key
    /// that function refuses, to the general path, which interns a new name.
    pub fn try_plain_string_key_set(&mut self, object: Value, key: Value, value: Value) -> bool {
        let Some(atom) = self.lookup_string_atom(key) else {
            return false;
        };
        if !self.plain_named_key(atom) {
            return false;
        }
        let indexed = self.object_has_lookup_index(object);
        (!indexed && self.keyed_add_hit(object, atom, value))
            || self
                .set_plain_key_property(object, atom, value, !indexed)
                .is_some()
    }

    /// `delete object[key]` of a string key on an ordinary object whose access its shape
    /// describes, as `delete_property_key` decides it: no property, or a configurable data
    /// property held in the shape, which goes. `None` leaves globals, exotic objects, boxed
    /// primitives, namespaces, side-table descriptors, accessors (lazy members among them) and
    /// the keys `plain_named_key` refuses to the general path.
    pub(in crate::vm) fn plain_string_key_delete(
        &mut self,
        object: Value,
        key: Value,
    ) -> Option<Value> {
        let data = self
            .heap
            .ordinary_object(object)
            .filter(|data| self.shape_holds_every_property(object, data))?;
        if !self.heap.is_string(key) {
            return None;
        }
        let Some(atom) = self.lookup_string_atom(key) else {
            return self.delete_unspelled_name(key);
        };
        if !self.plain_named_key(atom) {
            return None;
        }
        let key = PropertyKey::string(atom);
        let Some(slot) = self
            .property_shape_slot(data.shape(), key)
            .filter(|&slot| self.heap.property_get(data, slot).is_some())
        else {
            return Some(Value::TRUE);
        };
        let attributes = self
            .slot_attributes(data, slot)
            .filter(|found| !found.accessor)?;
        if !attributes.configurable {
            return Some(Value::FALSE);
        }
        self.delete_shape_slot(object, slot, key);
        Some(Value::TRUE)
    }

    /// The delete of a string key that no atom spells: it names no property of any shape, unless
    /// it is an array index, which the general path answers.
    fn delete_unspelled_name(&self, key: Value) -> Option<Value> {
        self.heap
            .string(key)?
            .host_string()
            .parse::<u32>()
            .is_err()
            .then_some(Value::TRUE)
    }

    /// Whether `object`'s shape alone holds and describes all its properties: no global
    /// declaration state, exotic access, boxed primitive, deferred namespace or side-table
    /// descriptor beside it.
    fn shape_holds_every_property(&self, object: Value, data: &Object) -> bool {
        !(data.has_exotic_access()
            || data.has_side_descriptors()
            || data.has_indexed_descriptors()
            || data.boxed_primitive().is_some()
            || data.deferred_module().is_some()
            || self.is_global_object(object))
    }

    /// Deletes `object`'s property `key`, held at `slot` of its shape.
    pub(in crate::vm) fn delete_shape_slot(
        &mut self,
        object: Value,
        slot: usize,
        key: PropertyKey,
    ) {
        self.heap.property_set(object, slot, Value::DELETED);
        self.delete_shape_property(object, key);
        self.note_meta_descriptor_write(object, key);
    }
}
