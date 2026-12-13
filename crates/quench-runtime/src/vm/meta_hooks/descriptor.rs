//! Metadata descriptor attachment, prototype unification, and typed-value named writes.

use super::super::property_key::PropertyKey;
use super::super::*;
use super::MetaHook;
use crate::heap::DescriptorHooks;
use smallvec::SmallVec;

impl Vm {
    /// Attaches or clears `meta` on `target`, unifying prototype lookup when `Index` is an object.
    /// A metatable that becomes the prototype (`C` of `C.__index = C`) is named by the layout
    /// (`Object::set_prototype_metatable`); any other is kept in the target's extras.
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
            .set_meta_descriptor(None);
        if let Some(descriptor) = next_meta {
            // A metatable made for one table (`setmetatable(o, {__index = C})`) is attached once:
            // its hooks are derived, not kept, so it carries no rare extras. One attached again
            // keeps them from its second attachment on.
            let attached_before = self
                .object_data(descriptor)
                .is_some_and(Object::is_meta_descriptor);
            self.mark_descriptor_object(descriptor);
            let hooks = self.descriptor_hooks(descriptor, attached_before);
            if hooks.has_newindex {
                self.record_meta_newindex_installed();
            }
            let proto = self.descriptor_prototype(target, hooks.index_table);
            self.sync_meta_prototype(target, proto);
            let data = self
                .object_data_mut(target)
                .expect("target checked as object");
            if !(proto.to_bits() == descriptor.to_bits() && data.set_prototype_metatable()) {
                data.set_meta_descriptor(Some(descriptor));
            }
            if self
                .object_data(target)
                .is_some_and(|data| data.was_used_as_prototype() && data.proto().is_null())
            {
                self.invalidate_after_prototype_change(target, false);
            }
        } else {
            self.sync_meta_prototype(target, Value::NULL);
        }
        self.purge_shadowing_undefined_properties(target);
        Ok(())
    }

    /// Makes `descriptor` the string primitives' metatable, and its `__index` table their
    /// prototype (`primitive_meta_prototype`).
    pub(crate) fn set_string_prototype(&mut self, descriptor: Value) {
        self.proto.string_meta = descriptor;
        self.proto.string = self.primitive_meta_prototype(descriptor);
        self.invalidate_field_caches();
    }

    /// `set_string_prototype` for number primitives.
    pub(crate) fn set_number_prototype(&mut self, descriptor: Value) {
        self.proto.number_meta = descriptor;
        self.proto.number = self.primitive_meta_prototype(descriptor);
        self.invalidate_field_caches();
    }

    /// The prototype a primitive metatable `descriptor` gives its primitives: its `__index`
    /// table, which reads then take as any prototype; null where `__index` is absent or a
    /// function, whose reads take the hook (`try_typed_non_object_get`).
    fn primitive_meta_prototype(&mut self, descriptor: Value) -> Value {
        if descriptor.is_null() {
            return Value::NULL;
        }
        self.mark_descriptor_object(descriptor);
        let prototype = self
            .descriptor_index_table(descriptor)
            .unwrap_or(Value::NULL);
        if !prototype.is_null() {
            self.adopt_prototype(prototype);
        }
        prototype
    }

    /// The `__index` hook of `descriptor` where it is a table, not a function.
    fn descriptor_index_table(&self, descriptor: Value) -> Option<Value> {
        let atom = self.meta_hook_atom(MetaHook::Index)?;
        let data = self.object_data(descriptor)?;
        let slot = self.shape_slot(data.shape(), atom)?;
        self.slot_data_value(data, slot)
            .filter(|value| self.call_target(*value).is_err() && self.object_data(*value).is_some())
    }

    /// A write of a primitive metatable's `__index` drops the prototype derived from it:
    /// the primitives' reads take the hook from then on.
    pub(in crate::vm) fn note_primitive_meta_index_write(&mut self, descriptor: Value) {
        if descriptor == self.proto.string_meta {
            self.proto.string = Value::NULL;
        }
        if descriptor == self.proto.number_meta {
            self.proto.number = Value::NULL;
        }
    }

    /// Marks `descriptor` a metatable. No cache depends on the mark: a store of a hook the mark
    /// guards (`is_meta_hook_write_atom`) is never cached, and the prototype a descriptor's
    /// `__index` gives its target invalidates as a prototype change (`sync_meta_prototype`).
    pub(in crate::vm) fn mark_descriptor_object(&mut self, descriptor: Value) {
        if self
            .object_data(descriptor)
            .is_some_and(|data| !data.is_meta_descriptor())
        {
            self.object_data_mut(descriptor)
                .expect("descriptor checked as object")
                .mark_as_meta_descriptor();
        }
    }

    /// `descriptor`'s hooks, derived and kept (`keep`, an attachment after the first) until a
    /// write of a hook drops them (`note_meta_descriptor_write`); derived each time before the
    /// hook names exist, when no such write is observed, and at a first attachment.
    fn descriptor_hooks(&mut self, descriptor: Value, keep: bool) -> DescriptorHooks {
        if let Some(hooks) = self
            .object_data(descriptor)
            .and_then(Object::descriptor_hooks)
        {
            return hooks;
        }
        let hooks = DescriptorHooks {
            index_table: self.descriptor_index_table(descriptor),
            has_newindex: self
                .meta_hook_atom(MetaHook::NewIndex)
                .and_then(|atom| {
                    let d = self.object_data(descriptor)?;
                    let slot = self.shape_slot(d.shape(), atom)?;
                    self.slot_data_value(d, slot)
                })
                .is_some_and(|v| !v.is_undefined()),
        };
        if keep && self.atom.meta_hooks.atoms.is_some() {
            self.object_data_mut(descriptor)
                .expect("descriptor checked as object")
                .set_descriptor_hooks(hooks);
        }
        hooks
    }

    /// The prototype a metatable whose `__index` table is `index_table` gives `target`: that
    /// table, unless `__index` writes were seen or the table's chain reaches `target`; else null.
    fn descriptor_prototype(&self, target: Value, index_table: Option<Value>) -> Value {
        index_table
            .filter(|value| {
                !self.atom.meta_hooks.index_mutated && !self.prototype_chain_reaches(*value, target)
            })
            .unwrap_or(Value::NULL)
    }

    fn sync_meta_prototype(&mut self, target: Value, proto: Value) {
        let current = self.object_data(target).map_or(Value::NULL, Object::proto);
        // A prototype is an object or null, whose identity is its bits.
        if current.to_bits() == proto.to_bits() {
            return;
        }
        let keeps_shape = self.prototype_change_keeps_shape(target);
        if !proto.is_null() {
            self.adopt_prototype(proto);
        }
        self.object_data_mut(target)
            .expect("target object")
            .set_proto(proto);
        self.invalidate_after_prototype_change(target, keeps_shape);
    }

    /// Readies `proto` to answer reads as a prototype: no retained nil of its own shadows
    /// the chain, and its names and record are marked as a prototype's. A prototype keeps no
    /// retained nil (`typed_undefined_store_needs_general`) and marks each atom it gains
    /// (`sync_prototype_nil_invalidation`), so one adopted before needs no scan again.
    fn adopt_prototype(&mut self, proto: Value) {
        if !self
            .object_data(proto)
            .is_some_and(Object::was_used_as_prototype)
        {
            self.purge_undefined_named_properties(proto);
            self.mark_prototype_shape_atoms(proto);
        }
        self.heap.mark_prototype(proto);
    }

    /// The names whose own slot of `target` holds `undefined`, in shape order: the question
    /// `undefined_named_atoms` answers in own-key order, without its allocations, and which
    /// most tables answer with none.
    fn undefined_named_atoms_unordered(&self, target: Value) -> SmallVec<[Atom; 4]> {
        let Some(data) = self.object_data(target) else {
            return SmallVec::new();
        };
        let facts = self.shapes[data.shape() as usize].facts;
        if !facts.slot_getters()
            && !facts.accessor_pairs()
            && !self.heap.may_hold_undefined_value(data)
        {
            return SmallVec::new();
        }
        self.shape_entries(data.shape())
            .filter_map(|(key, slot)| match key {
                PropertyKey::String(atom) => Some((atom, slot)),
                _ => None,
            })
            .filter(|&(atom, slot)| {
                self.slot_data_value(data, slot as usize)
                    .is_some_and(Value::is_undefined)
                    && !self.is_internal_property_name(atom)
            })
            .map(|(atom, _)| atom)
            .collect()
    }

    fn undefined_named_atoms(&self, target: Value) -> Vec<Atom> {
        self.own_named_slots(target)
            .into_iter()
            .filter(|&(_, slot)| {
                self.object_data(target)
                    .and_then(|data| self.slot_data_value(data, slot))
                    .is_some_and(Value::is_undefined)
            })
            .map(|(atom, _)| atom)
            .collect()
    }

    fn purge_undefined_named_properties(&mut self, target: Value) {
        for atom in self.undefined_named_atoms(target).into_iter().rev() {
            self.delete_typed_named_property(target, atom);
        }
    }

    fn purge_shadowing_undefined_properties(&mut self, target: Value) {
        let undefined = self.undefined_named_atoms_unordered(target);
        if undefined.is_empty() {
            return;
        }
        let retain_nil = !self.atom.meta_hooks.index_mutated
            && self
                .object_data(target)
                .is_some_and(|d| !d.was_used_as_prototype() && !d.proto().is_null());
        if retain_nil
            && !undefined
                .iter()
                .any(|&atom| self.prototype_chain_defines_atom(target, atom))
        {
            for atom in undefined {
                self.note_nil_retained_on_object(target, atom);
            }
            return;
        }
        for atom in self.undefined_named_atoms(target).into_iter().rev() {
            if !retain_nil || self.prototype_chain_defines_atom(target, atom) {
                self.delete_typed_named_property(target, atom);
            } else {
                self.note_nil_retained_on_object(target, atom);
            }
        }
    }

    /// Removes a typed-value named property, preserving cursor identity for `next_entry`.
    pub(in crate::vm) fn delete_typed_named_property(&mut self, object: Value, atom: Atom) {
        let Some(slot) = self.own_shape_slot(object, atom) else {
            return;
        };
        let key = PropertyKey::string(atom);
        self.atom.meta_hooks.last_deleted_named = Some((object, atom));
        self.delete_shape_slot(object, slot, key);
    }

    pub(in crate::vm) fn prototype_chain_defines_atom(&self, receiver: Value, atom: Atom) -> bool {
        let key = PropertyKey::string(atom);
        let mut current = self
            .object_data(receiver)
            .map_or(Value::NULL, Object::proto);
        for _ in 0..super::MAX_META_CHAIN {
            let Some(data) = self.object_data(current) else {
                return false;
            };
            if self.property_shape_slot(data.shape(), key).is_some() {
                return true;
            }
            current = data.proto();
            if current.is_null() {
                return false;
            }
        }
        true
    }

    /// Handles `NewIndex` interception and `undefined` retention/deletion on named writes under `KeyRule::TypedValue`.
    /// Whether a typed store of `value` to `atom` on `receiver` (`handle_typed_named_write`)
    /// writes nothing: `nil` to a table's absent key that no `__newindex` hook sees and that
    /// names no metatable field.
    pub fn typed_nil_store_writes_nothing(
        &self,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        value.is_undefined()
            && !self.is_meta_hook_write_atom(atom)
            && self.object_data(receiver).is_some()
            && self.own_shape_slot(receiver, atom).is_none()
            && self.raw_meta_hook(receiver, MetaHook::NewIndex).is_none()
    }

    pub(in crate::vm) fn handle_typed_named_write(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<bool, JsError> {
        let key = PropertyKey::string(atom);
        let own_slot = self.own_shape_slot(receiver, atom);
        let own_live = own_slot.is_some_and(|slot| {
            self.object_data(receiver)
                .and_then(|data| self.slot_data_value(data, slot))
                .is_some_and(|v| !v.is_undefined())
        });
        if !own_live && self.raw_meta_hook(receiver, MetaHook::NewIndex).is_some() {
            let key_value = self.atom_string(atom);
            return self.invoke_meta_newindex(p, receiver, key_value, value);
        }
        if value.is_undefined() {
            if let Some(slot) = own_slot {
                if !self.typed_undefined_store_needs_general(receiver, atom)
                    && !self.prototype_chain_defines_atom(receiver, atom)
                {
                    self.write_shape_slot(receiver, key, slot, Value::UNDEFINED);
                    self.note_nil_retained_on_object(receiver, atom);
                } else {
                    self.atom.meta_hooks.last_deleted_named = Some((receiver, atom));
                    self.delete_shape_slot(receiver, slot, key);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }
}
