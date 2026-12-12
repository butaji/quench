//! Metadata descriptor attachment, prototype unification, and typed-value named writes.

use super::super::property_key::PropertyKey;
use super::super::*;
use super::MetaHook;

const INLINE_UNDEFINED_ATOMS: usize = 8;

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
        if let Some(descriptor) = next_meta {
            self.mark_descriptor_object(descriptor);
            if let Some(index_val) = self.single_index_slot_value(descriptor) {
                self.unify_descriptor_prototype_value(target, Some(index_val));
            } else {
                self.note_hooks_on_descriptor(descriptor);
                self.unify_descriptor_prototype(target, descriptor);
            }
            self.store_meta_descriptor_link(target, Some(descriptor));
            if self
                .object_data(target)
                .is_some_and(|data| data.was_used_as_prototype() && data.proto().is_null())
            {
                self.invalidate_after_prototype_change(target, false);
            }
        } else {
            self.store_meta_descriptor_link(target, None);
            self.sync_meta_prototype(target, Value::NULL);
        }
        self.purge_shadowing_undefined_properties(target);
        Ok(())
    }

    fn descriptor_has_hook(&self, descriptor: Value, hook: MetaHook) -> bool {
        self.meta_hook_atom(hook)
            .and_then(|atom| {
                let d = self.object_data(descriptor)?;
                let slot = self.shape_slot(d.shape(), atom)?;
                self.slot_data_value(d, slot)
            })
            .is_some_and(|v| !v.is_undefined())
    }

    fn single_index_slot_value(&self, descriptor: Value) -> Option<Value> {
        let index_atom = self.meta_hook_atom(MetaHook::Index)?;
        let data = self.object_data(descriptor)?;
        let shape = &self.shapes[data.shape() as usize];
        if shape.storage_len != 1
            || shape.parent != 0
            || shape.facts.slot_getters()
            || shape.facts.accessor_pairs()
        {
            return None;
        }
        let ShapeTransition::Add { key, slot: 0, .. } = shape.transition else {
            return None;
        };
        if key != PropertyKey::string(index_atom) {
            return None;
        }
        self.heap.property_get(data, 0)
    }

    fn note_hooks_on_descriptor(&mut self, descriptor: Value) {
        if !self.atom.meta_hooks.newindex_installed
            && self.descriptor_has_hook(descriptor, MetaHook::NewIndex)
        {
            self.record_meta_newindex_installed();
        }
        if !self.atom.meta_hooks.eq_installed && self.descriptor_has_hook(descriptor, MetaHook::Eq) {
            self.atom.meta_hooks.eq_installed = true;
        }
    }

    fn matches_or_installs_proto_default_descriptor(&mut self, proto: Value, desc: Value) -> bool {
        *self
            .atom
            .meta_hooks
            .proto_default_descriptors
            .entry(proto)
            .or_insert(desc)
            == desc
    }

    fn store_meta_descriptor_link(&mut self, target: Value, descriptor: Option<Value>) {
        let proto = self
            .object_data(target)
            .map_or(Value::NULL, Object::proto);
        self.object_data_mut(target)
            .expect("target checked as object")
            .set_has_meta_descriptor(descriptor.is_some());
        match descriptor {
            Some(desc)
                if !proto.is_null()
                    && self.matches_or_installs_proto_default_descriptor(proto, desc) =>
            {
                self.remove_side_descriptor(target);
            }
            Some(desc) => self.insert_side_descriptor(target, desc),
            None => self.remove_side_descriptor(target),
        }
    }

    pub(super) fn prune_proto_default_descriptors(&mut self, full: bool) {
        let (heap, meta) = (&self.heap, &mut self.atom.meta_hooks);
        if !meta.proto_default_descriptors.is_empty() {
            meta.proto_default_descriptors
                .retain(|&proto, _| (!full && heap.is_old(proto)) || heap.is_live(proto));
        }
    }

    pub(super) fn prune_old_to_young_side_descriptors(&mut self) {
        let (heap, meta) = (&self.heap, &mut self.atom.meta_hooks);
        meta.old_to_young_side_descriptors.retain(|&(owner, desc)| {
            heap.is_live(owner)
                && heap.is_old(owner)
                && meta.side_descriptors.get(&owner) == Some(&desc)
                && !heap.is_old(desc)
        });
    }

    #[inline]
    pub(super) fn primitive_meta_descriptor(&self, value: Value) -> Option<Value> {
        if self.heap.is_string(value) && !self.proto.string_meta.is_null() {
            return Some(self.proto.string_meta);
        }
        let is_num = value.as_number().is_some()
            || matches!(self.heap.get(value), Some(Cell::ExactInt64(_)));
        (is_num && !self.proto.number_meta.is_null()).then_some(self.proto.number_meta)
    }

    /// Makes `descriptor` the string primitives' metatable, and its `__index` table their
    /// prototype (`primitive_meta_prototype`).
    pub(crate) fn set_string_prototype(&mut self, descriptor: Value) {
        let old = self.proto.string;
        self.proto.string_meta = descriptor;
        self.proto.string = self.primitive_meta_prototype(descriptor);
        self.retire_primitive_prototype(old);
        self.invalidate_field_caches();
    }

    /// `set_string_prototype` for number primitives.
    pub(crate) fn set_number_prototype(&mut self, descriptor: Value) {
        let old = self.proto.number;
        self.proto.number_meta = descriptor;
        self.proto.number = self.primitive_meta_prototype(descriptor);
        self.retire_primitive_prototype(old);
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
            let old = std::mem::replace(&mut self.proto.string, Value::NULL);
            self.retire_primitive_prototype(old);
        }
        if descriptor == self.proto.number_meta {
            let old = std::mem::replace(&mut self.proto.number, Value::NULL);
            self.retire_primitive_prototype(old);
        }
    }

    fn retire_primitive_prototype(&mut self, old: Value) {
        if !old.is_null() {
            self.field.holder_hints.retire_holder(old);
            self.invalidate_field_caches();
        }
    }

    /// Marks `descriptor` a metatable. No cache depends on the mark: a store of a hook the mark
    /// guards (`is_meta_hook_write_atom`) is never cached, and the prototype a descriptor's
    /// `__index` gives its target invalidates as a prototype change (`sync_meta_prototype`).
    pub(in crate::vm) fn mark_descriptor_object(&mut self, descriptor: Value) {
        if let Some(meta_data) = self.object_data_mut(descriptor) {
            meta_data.mark_as_meta_descriptor();
        }
    }

    fn unify_descriptor_prototype(&mut self, target: Value, descriptor: Value) {
        let index_hook = self.descriptor_index_table(descriptor);
        self.unify_descriptor_prototype_value(target, index_hook);
    }

    fn unify_descriptor_prototype_value(&mut self, target: Value, index_value: Option<Value>) {
        let index_hook = index_value
            .filter(|value| {
                !self.atom.meta_hooks.index_mutated
                    && !self.is_callable(*value)
                    && self.object_data(*value).is_some()
                    && !self.prototype_chain_reaches(*value, target)
            })
            .unwrap_or(Value::NULL);
        self.sync_meta_prototype(target, index_hook);
    }

    fn sync_meta_prototype(&mut self, target: Value, proto: Value) {
        let current = self
            .object_data(target)
            .map_or(Value::NULL, Object::proto);
        if current == proto {
            return;
        }
        let keeps_shape = self.prototype_change_keeps_shape(target);
        let already_proto = !proto.is_null()
            && self
                .object_data(proto)
                .is_some_and(Object::was_used_as_prototype);
        let shadows_nil = match (!proto.is_null(), already_proto && keeps_shape) {
            (true, false) => {
                if !already_proto {
                    self.purge_undefined_named_properties(proto);
                    self.heap.mark_prototype(proto);
                }
                self.mark_prototype_shape_atoms(proto)
            }
            _ => false,
        };
        self.object_data_mut(target)
            .expect("target object")
            .set_proto(proto);
        self.invalidate_after_meta_prototype_change(target, keeps_shape, shadows_nil);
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

    fn plain_slots_if_safe<'a>(
        &'a self,
        data: &Object,
        entry: &Shape,
        inline_buf: &'a mut [Value; crate::staged::object_encoding::INLINE_PROPERTY_COUNT],
    ) -> Option<&'a [Value]> {
        if entry.is_dictionary() || entry.facts.slot_getters() || entry.facts.accessor_pairs() {
            return None;
        }
        let len = entry.storage_len();
        if let Some(slice) = self.heap.plain_arena_slice(data, len) {
            return Some(slice);
        }
        if let Some(inline) = data.inline_properties() {
            *inline_buf = inline;
            return Some(&inline_buf[..len.min(inline_buf.len())]);
        }
        None
    }

    #[inline(always)]
    fn slot_is_undefined(&self, data: &Object, plain_slice: Option<&[Value]>, slot: usize) -> bool {
        match plain_slice {
            Some(slice) => slice.get(slot).is_some_and(|v| v.is_undefined()),
            None => self.slot_data_value(data, slot).is_some_and(Value::is_undefined),
        }
    }

    fn has_undefined_named_slot(&self, target: Value) -> bool {
        let Some(data) = self.object_data(target) else {
            return false;
        };
        let shape = data.shape();
        let entry = &self.shapes[shape as usize];
        let mut inline_buf =
            [Value::UNDEFINED; crate::staged::object_encoding::INLINE_PROPERTY_COUNT];
        if let Some(slice) = self.plain_slots_if_safe(data, entry, &mut inline_buf) {
            return slice.iter().any(|v| v.is_undefined());
        }
        if self.shape_is_dictionary(shape) {
            return true;
        }
        let len = entry.storage_len();
        (0..len).any(|slot| {
            self.slot_data_value(data, slot)
                .is_some_and(Value::is_undefined)
        })
    }

    fn collect_undefined_named_atoms_rev(
        &self,
        target: Value,
    ) -> smallvec::SmallVec<[Atom; INLINE_UNDEFINED_ATOMS]> {
        let mut out = smallvec::SmallVec::new();
        let Some(data) = self.object_data(target) else {
            return out;
        };
        let shape = data.shape();
        let entry = &self.shapes[shape as usize];
        let mut inline_buf =
            [Value::UNDEFINED; crate::staged::object_encoding::INLINE_PROPERTY_COUNT];
        let plain = self.plain_slots_if_safe(data, entry, &mut inline_buf);
        if !entry.is_dictionary() {
            if let Some(index) = entry.lookup_index.get() {
                self.push_undefined_from_index(data, plain, index, &mut out);
                return out;
            }
            if !entry.facts.deletions() {
                self.push_undefined_from_adds(data, plain, shape, &mut out);
                return out;
            }
        }
        for (atom, slot) in self.own_named_slots(target).into_iter().rev() {
            if self.slot_is_undefined(data, plain, slot) {
                out.push(atom);
            }
        }
        out
    }

    fn push_undefined_from_index(
        &self,
        data: &Object,
        plain: Option<&[Value]>,
        index: &ShapeLookupIndex,
        out: &mut smallvec::SmallVec<[Atom; INLINE_UNDEFINED_ATOMS]>,
    ) {
        for &(key, slot) in index.entries.iter().rev() {
            if let PropertyKey::String(atom) = key
                && slot != super::super::shape_lookup::VACANT_SLOT
                && !self.is_internal_property_name(atom)
                && self.slot_is_undefined(data, plain, slot as usize)
            {
                out.push(atom);
            }
        }
    }

    fn push_undefined_from_adds(
        &self,
        data: &Object,
        plain: Option<&[Value]>,
        shape: u32,
        out: &mut smallvec::SmallVec<[Atom; INLINE_UNDEFINED_ATOMS]>,
    ) {
        let mut current = Some(shape);
        while let Some(id) = current {
            let link = &self.shapes[id as usize];
            if let ShapeTransition::Add {
                key: PropertyKey::String(atom),
                slot,
                ..
            } = link.transition
                && !self.is_internal_property_name(atom)
                && self.slot_is_undefined(data, plain, slot as usize)
            {
                out.push(atom);
            }
            current = link.parent();
        }
    }

    fn purge_undefined_named_properties(&mut self, target: Value) {
        if !self.has_undefined_named_slot(target) {
            return;
        }
        for atom in self.collect_undefined_named_atoms_rev(target) {
            self.delete_typed_named_property(target, atom);
        }
    }

    fn purge_shadowing_undefined_properties(&mut self, target: Value) {
        if !self.has_undefined_named_slot(target) {
            return;
        }
        let undefined_atoms = self.collect_undefined_named_atoms_rev(target);
        if undefined_atoms.is_empty() {
            return;
        }
        let retain_nil = !self.atom.meta_hooks.index_mutated
            && self
                .object_data(target)
                .is_some_and(|d| !d.was_used_as_prototype() && !d.proto().is_null());
        for atom in undefined_atoms.into_iter().rev() {
            if !retain_nil
                || (self.is_prototype_atom(atom) && self.prototype_chain_defines_atom(target, atom))
            {
                self.delete_typed_named_property(target, atom);
            } else {
                self.note_nil_retained_on_object(target, atom);
            }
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
