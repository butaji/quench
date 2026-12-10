//! Metadata descriptor attachment, prototype unification, and typed-value named writes.

use super::super::property_key::PropertyKey;
use super::super::*;
use super::MetaHook;

impl Vm {
    /// Attaches or clears `meta` on `target`, unifying prototype lookup when `Index` is an object.
    pub(crate) fn set_meta_descriptor(
        &mut self,
        target: Value,
        meta: Value,
    ) -> Result<(), JsError> {
        if self.object_data(target).is_none() {
            return Err(JsError("bad argument #1 to set_meta_descriptor".into()));
        }
        let next_meta = (!meta.is_undefined() && !meta.is_null()).then_some(meta);
        self.object_data_mut(target)
            .expect("target checked as object")
            .set_meta_descriptor(next_meta);
        if let Some(descriptor) = next_meta {
            self.mark_descriptor_object(descriptor);
            self.unify_descriptor_prototype(target, descriptor);
            if self
                .object_data(target)
                .is_some_and(|data| data.was_used_as_prototype() && data.proto().is_null())
            {
                self.invalidate_after_prototype_change(target, false);
            }
        } else {
            self.sync_meta_prototype(target, Value::NULL);
        }
        self.purge_undefined_named_properties(target);
        Ok(())
    }

    pub(crate) fn set_string_prototype(&mut self, value: Value) {
        if !value.is_null() {
            self.mark_descriptor_object(value);
        }
        self.proto.string = value;
        self.invalidate_field_caches();
    }

    pub(crate) fn set_number_prototype(&mut self, value: Value) {
        if !value.is_null() {
            self.mark_descriptor_object(value);
        }
        self.proto.number = value;
        self.invalidate_field_caches();
    }

    pub(in crate::vm) fn mark_descriptor_object(&mut self, descriptor: Value) {
        if let Some(meta_data) = self.object_data(descriptor)
            && !meta_data.is_meta_descriptor()
        {
            self.object_data_mut(descriptor)
                .expect("descriptor object")
                .mark_as_meta_descriptor();
            self.invalidate_field_caches();
        }
    }

    fn unify_descriptor_prototype(&mut self, target: Value, descriptor: Value) {
        let index_hook = self
            .meta_hook_atom(MetaHook::Index)
            .and_then(|atom| {
                let data = self.object_data(descriptor)?;
                let slot = self.shape_slot(data.shape(), atom)?;
                self.slot_data_value(data, slot)
            })
            .filter(|value| {
                !self.atom.meta_hooks.index_mutated
                    && self.call_target(*value).is_err()
                    && self.object_data(*value).is_some()
            })
            .filter(|value| !self.prototype_chain_reaches(*value, target))
            .unwrap_or(Value::NULL);
        self.sync_meta_prototype(target, index_hook);
    }

    fn sync_meta_prototype(&mut self, target: Value, proto: Value) {
        let current = self
            .object_data(target)
            .map_or(Value::NULL, Object::proto);
        if self.same_value(current, proto) {
            return;
        }
        let keeps_shape = self.prototype_change_keeps_shape(target);
        if !proto.is_null() {
            self.heap.mark_prototype(proto);
        }
        self.object_data_mut(target)
            .expect("target object")
            .set_proto(proto);
        self.invalidate_after_prototype_change(target, keeps_shape);
    }

    fn purge_undefined_named_properties(&mut self, target: Value) {
        let undefined_atoms: Vec<Atom> = self
            .own_named_slots(target)
            .into_iter()
            .filter(|&(_, slot)| {
                self.object_data(target)
                    .and_then(|data| self.slot_data_value(data, slot))
                    .is_some_and(Value::is_undefined)
            })
            .map(|(atom, _)| atom)
            .collect();
        for atom in undefined_atoms.into_iter().rev() {
            self.delete_typed_named_property(target, atom);
        }
    }

    /// Removes a typed-value named property, preserving cursor identity for `next_entry`.
    pub(in crate::vm) fn delete_typed_named_property(&mut self, object: Value, atom: Atom) {
        let Some(slot) = self
            .object_data(object)
            .and_then(|data| self.property_shape_slot(data.shape(), PropertyKey::string(atom)))
        else {
            return;
        };
        let key = PropertyKey::string(atom);
        self.atom.meta_hooks.last_deleted_named = Some((object, atom));
        self.delete_shape_slot(object, slot, key);
    }

    /// Handles `NewIndex` interception and `undefined` deletion on named writes under `KeyRule::TypedValue`.
    pub(in crate::vm) fn handle_typed_named_write(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<bool, JsError> {
        let key = PropertyKey::string(atom);
        let own_slot = self
            .object_data(receiver)
            .and_then(|data| self.property_shape_slot(data.shape(), key));
        if own_slot.is_none()
            && self.raw_meta_hook(receiver, MetaHook::NewIndex).is_some()
        {
            let key_value = self.atom_string(atom);
            return self.invoke_meta_newindex(p, receiver, key_value, value);
        }
        if value.is_undefined() {
            if let Some(slot) = own_slot {
                self.atom.meta_hooks.last_deleted_named = Some((receiver, atom));
                self.delete_shape_slot(receiver, slot, key);
            }
            return Ok(true);
        }
        Ok(false)
    }
}
