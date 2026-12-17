//! Metadata descriptor attachment, prototype unification, and typed-value named writes.

use super::super::property_key::PropertyKey;
use super::super::*;
use quench_rows::SlotIndex;
use super::{AttachPlan, HookSet, MetaHook, NIL_CANDIDATES, PrimitiveCell};
use crate::heap::DescriptorHooks;
use smallvec::SmallVec;

impl Vm {
    /// Attaches or clears `meta` on `target`, unifying prototype lookup when `Index` is an object.
    /// The metatable is a slot of the target's layout (`write_metatable_slot`).
    pub(crate) fn set_meta_descriptor(
        &mut self,
        target: Value,
        meta: Value,
    ) -> Result<(), JsError> {
        if self.object_data(target).is_none() {
            return Err(JsError("bad argument #1 to set_meta_descriptor".into()));
        }
        let next_meta = (!meta.is_undefined() && !meta.is_null()).then_some(meta);
        let plan_inputs = next_meta.and_then(|descriptor| self.attach_plan_inputs(target, descriptor));
        if let (Some(descriptor), Some(inputs)) = (next_meta, plan_inputs)
            && let Some(plan) = self.attach_by_plan(target, descriptor, inputs)
        {
            if !self.purge_by_plan(target, plan) {
                self.purge_shadowing_undefined_properties(target);
            }
            return Ok(());
        }
        let proto = match next_meta {
            Some(descriptor) => self.attach_descriptor(target, descriptor),
            None => Value::NULL,
        };
        self.write_metatable_slot(target, next_meta.unwrap_or(Value::NULL));
        self.sync_meta_prototype(target, proto);
        if next_meta.is_some()
            && self
                .object_data(target)
                .is_some_and(|data| self.heap.object_was_used_as_prototype(target) && data.proto().is_null())
        {
            self.invalidate_after_prototype_change(target, false);
        }
        if let (Some(descriptor), Some(inputs)) = (next_meta, plan_inputs) {
            self.keep_attach_plan(target, descriptor, inputs, proto);
        }
        self.purge_shadowing_undefined_properties(target);
        Ok(())
    }

    /// The shapes an attachment plan is keyed by (`AttachPlan`): `target`'s where it is a fresh
    /// table, an ordinary object that no object inherits from with no prototype and no metatable,
    /// and `descriptor`'s where it is an ordinary object, while no write of `__index` was seen
    /// (`descriptor_prototype`). `None` for any other attachment, which takes the general path.
    fn attach_plan_inputs(&self, target: Value, descriptor: Value) -> Option<(quench_edge::ShapeId, quench_edge::ShapeId)> {
        if self.atom.meta_hooks.index_mutated || self.heap.object_was_used_as_prototype(target) {
            return None;
        }
        let data = self.heap.ordinary_object(target)?;
        if !data.proto().is_null() || self.has_metatable(data) {
            return None;
        }
        Some((data.shape(), self.heap.ordinary_object(descriptor)?.shape()))
    }

    /// The attachment of `descriptor` to the fresh table `target` by the plan kept for their
    /// shapes (`inputs`): where `descriptor`'s `__index` slot holds an ordinary table that already
    /// serves as a prototype, the general attachment would mark `descriptor` (`meta_to`), add
    /// `target`'s metatable slot (`to`) and give `target` that table as its prototype, and nothing
    /// else: the hooks it records were recorded installed when the plan was kept, adopting an
    /// adopted prototype only marks it, and no chain reaches a table that no object inherits from,
    /// so a prototype change of `target` invalidates nothing (`invalidate_after_prototype_change`).
    /// `None`, with nothing done, for any other.
    fn attach_by_plan(&mut self, target: Value, descriptor: Value, inputs: (quench_edge::ShapeId, quench_edge::ShapeId)) -> Option<AttachPlan> {
        let (from, meta_from) = inputs;
        let Some(plan) = self.atom.meta_hooks.attach_plans[AttachPlan::index(from, meta_from)]
            .filter(|plan| plan.from == from && plan.meta_from == meta_from)
        else {
            return None;
        };
        let Some(proto) = self
            .heap
            .ordinary_object(descriptor)
            .and_then(|data| self.slot_data_value(data, plan.index_slot))
        else {
            return None;
        };
        if self.heap.ordinary_object(proto).is_none() || !self.heap.object_was_used_as_prototype(proto) {
            return None;
        }
        if plan.meta_to != meta_from {
            self.heap.property_add(descriptor, Value::TRUE, plan.meta_to);
        }
        self.heap.property_add(target, descriptor, plan.to);
        self.heap.mark_prototype(proto);
        self.heap
            .object_mutation(target)
            .expect("target checked as an ordinary object")
            .set_prototype(proto);
        Some(plan)
    }

    /// `purge_shadowing_undefined_properties` of a table just attached by `plan`, which retains
    /// every `nil` among its named slots (`AttachPlan::nil_candidates`): the attachment gave it a
    /// prototype and it serves as none, and no `__index` write was seen, so the general purge
    /// would retain each one no prototype chain defines and note it. False, with nothing done,
    /// where the plan names no candidates or the chain may define one: the general purge decides.
    fn purge_by_plan(&mut self, target: Value, plan: AttachPlan) -> bool {
        let Some((candidates, count)) = plan.nil_candidates else {
            return false;
        };
        let Some(data) = self.heap.ordinary_object(target) else {
            return false;
        };
        let mut retained: SmallVec<[Atom; NIL_CANDIDATES]> = SmallVec::new();
        for &(slot, atom) in &candidates[..usize::from(count)] {
            if self.heap.property_get(data, slot as usize).is_some_and(Value::is_undefined) {
                if self.chain_may_define(target, atom) {
                    return false;
                }
                retained.push(atom);
            }
        }
        for atom in retained {
            self.note_nil_retained_on_object(target, atom);
        }
        true
    }

    /// Keeps the general attachment of `descriptor` to the fresh table `target` that `inputs`
    /// named as its plan (`attach_by_plan`), where it was one: `descriptor`'s only hook key is
    /// `__index` and its table became `target`'s prototype `proto`, `target` gained one appended
    /// slot and `descriptor` at most one.
    fn keep_attach_plan(&mut self, target: Value, descriptor: Value, inputs: (quench_edge::ShapeId, quench_edge::ShapeId), proto: Value) {
        let (from, meta_from) = inputs;
        if proto.is_null() || self.heap.ordinary_object(proto).is_none() {
            return;
        }
        let (Some(to), Some(meta_to)) = (
            self.heap.ordinary_object(target).map(Object::shape),
            self.heap.ordinary_object(descriptor).map(Object::shape),
        ) else {
            return;
        };
        let Some(index_atom) = self.meta_hook_atom(MetaHook::Index) else {
            return;
        };
        let Some(index_slot) = self.shape_slot(meta_to, index_atom) else {
            return;
        };
        if self.shape_slot(meta_from, index_atom) != Some(index_slot)
            || !self.shape_appends_one_slot(from, to)
            || (meta_to != meta_from && !self.shape_appends_one_slot(meta_from, meta_to))
            || !self.shape_hooks_only_index(meta_from)
        {
            return;
        }
        let plan = AttachPlan { from, meta_from, to, meta_to, index_slot, nil_candidates: self.nil_candidates(from) };
        self.atom.meta_hooks.attach_plans[AttachPlan::index(from, meta_from)] = Some(plan);
    }

    /// The named data slots of a fresh table of `shape` whose `nil` an attachment retains
    /// (`undefined_named_atoms_unordered`), with their names: `None` past `NIL_CANDIDATES`.
    fn nil_candidates(&self, shape: quench_edge::ShapeId) -> Option<([(u32, Atom); NIL_CANDIDATES], u8)> {
        let mut found: SmallVec<[(u32, Atom); NIL_CANDIDATES]> = SmallVec::new();
        self.visit_shape_entries(shape, |key, slot| {
            if let PropertyKey::String(atom) = key
                && !self.is_internal_property_name(atom)
                && self
                    .shape_slot_attributes(shape, SlotIndex::from_word(slot))
                    .and_then(ShapeAttributes::data)
                    .is_some()
            {
                found.push((slot, atom));
            }
        });
        if found.len() > NIL_CANDIDATES {
            return None;
        }
        let mut candidates = [(0, Atom::from_raw(0)); NIL_CANDIDATES];
        candidates[..found.len()].copy_from_slice(&found);
        Some((candidates, found.len() as u8))
    }

    /// Whether `__index` is the only hook name among `shape`'s keys: a metatable of the shape has
    /// no hook but `__index`, whatever its slots hold.
    fn shape_hooks_only_index(&self, shape: quench_edge::ShapeId) -> bool {
        let mut only_index = true;
        self.visit_shape_entries(shape, |key, _| {
            if let PropertyKey::String(atom) = key
                && self.meta_hook_of_atom(atom).is_some_and(|hook| hook != MetaHook::Index)
            {
                only_index = false;
            }
        });
        only_index
    }

    /// Marks `descriptor` a metatable and derives the prototype it gives `target`. A metatable
    /// made for one table (`setmetatable(o, {__index = C})`) is attached once: its hooks are
    /// derived, not kept. One attached again keeps them from its second attachment on.
    fn attach_descriptor(&mut self, target: Value, descriptor: Value) -> Value {
        let attached_before = self
            .object_data(descriptor)
            .is_some_and(|data| self.is_metatable(data));
        self.mark_descriptor_object(descriptor);
        let hooks = self.descriptor_hooks(descriptor, attached_before);
        self.record_meta_hooks_installed(hooks.hooks);
        self.descriptor_prototype(target, hooks.index_table)
    }

    /// Makes `descriptor` the string primitives' metatable, and its `__index` table their
    /// prototype (`primitive_meta_prototype`).
    pub(crate) fn set_string_prototype(&mut self, descriptor: Value) {
        self.set_primitive_meta(PrimitiveCell::String, descriptor);
    }

    /// `set_string_prototype` for number primitives.
    pub(crate) fn set_number_prototype(&mut self, descriptor: Value) {
        self.set_primitive_meta(PrimitiveCell::Number, descriptor);
    }

    /// Writes the metatable of primitive `cell`, then the prototype its `__index` gives it.
    fn set_primitive_meta(&mut self, cell: PrimitiveCell, descriptor: Value) {
        match cell {
            PrimitiveCell::String => self.proto.string_meta = descriptor,
            PrimitiveCell::Number => self.proto.number_meta = descriptor,
        }
        let prototype = self.primitive_meta_prototype(descriptor);
        self.set_primitive_prototype(cell, prototype);
    }

    /// The one write of a primitive's prototype cell. It retires the META_HOOKS dependents that
    /// read the cell, so every writer goes through here; the raw field is not written elsewhere.
    pub(in crate::vm) fn set_primitive_prototype(&mut self, cell: PrimitiveCell, prototype: Value) {
        match cell {
            PrimitiveCell::String => self.proto.string = prototype,
            PrimitiveCell::Number => self.proto.number = prototype,
        }
        self.retire_dependency(super::super::specializations::META_HOOKS);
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
            self.set_primitive_prototype(PrimitiveCell::String, Value::NULL);
        }
        if descriptor == self.proto.number_meta {
            self.set_primitive_prototype(PrimitiveCell::Number, Value::NULL);
        }
    }

    /// `descriptor`'s hooks, derived and kept (`keep`, an attachment after the first) until a
    /// write of a hook drops them (`note_meta_descriptor_write`); derived each time before the
    /// hook names exist, when no such write is observed, and at a first attachment.
    fn descriptor_hooks(&mut self, descriptor: Value, keep: bool) -> DescriptorHooks {
        if let Some(hooks) = self
            .object_data(descriptor)
            .and_then(|object| object.descriptor_hooks(self.heap.extras_arena()))
        {
            return hooks;
        }
        let hooks = DescriptorHooks {
            index_table: self.descriptor_index_table(descriptor),
            hooks: self.descriptor_hook_set(descriptor),
        };
        if keep && self.atom.meta_hooks.atoms.is_some() {
            self.heap
                .set_object_descriptor_hooks(descriptor, hooks)
                .expect("descriptor checked as object");
        }
        hooks
    }

    /// The hooks `descriptor`'s own slots hold.
    fn descriptor_hook_set(&self, descriptor: Value) -> HookSet {
        let Some(data) = self.object_data(descriptor) else {
            return HookSet::default();
        };
        let mut hooks = HookSet::default();
        self.visit_shape_entries(data.shape(), |key, slot| {
            if let PropertyKey::String(atom) = key
                && let Some(hook) = self.meta_hook_of_atom(atom)
                && self
                    .slot_data_value(data, SlotIndex::from_word(slot))
                    .is_some_and(|value| !value.is_undefined())
            {
                hooks = hooks.union(HookSet::of(hook));
            }
        });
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
        self.heap
            .object_mutation(target)
            .expect("target object")
            .set_prototype(proto);
        self.invalidate_after_prototype_change(target, keeps_shape);
    }

    /// Readies `proto` to answer reads as a prototype: no retained nil of its own shadows
    /// the chain, and its names and record are marked as a prototype's. A prototype keeps no
    /// retained nil (`typed_undefined_store_needs_general`) and marks each atom it gains
    /// (`sync_prototype_nil_invalidation`), so one adopted before needs no scan again.
    fn adopt_prototype(&mut self, proto: Value) {
        if !self
            .object_data(proto)
            .is_some_and(|object| object.was_used_as_prototype(self.heap.extras_arena()))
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
        if !self.heap.may_hold_undefined_value(data) {
            return SmallVec::new();
        }
        let mut atoms = SmallVec::new();
        let mut visit = |key: PropertyKey, slot: u32| {
            if let PropertyKey::String(atom) = key
                && self.retained_nil_slot(data, SlotIndex::from_word(slot))
                && !self.is_internal_property_name(atom)
            {
                atoms.push(atom);
            }
        };
        self.visit_shape_entries(data.shape(), &mut visit);
        atoms
    }

    fn undefined_named_atoms(&self, target: Value) -> Vec<Atom> {
        self.own_named_slots(target)
            .into_iter()
            .filter(|&(_, slot)| {
                self.object_data(target)
                    .is_some_and(|data| self.retained_nil_slot(data, slot))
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
                .is_some_and(|d| !self.heap.object_was_used_as_prototype(target) && !d.proto().is_null());
        if retain_nil
            && !undefined
                .iter()
                .any(|&atom| self.chain_may_define(target, atom))
        {
            for atom in undefined {
                self.note_nil_retained_on_object(target, atom);
            }
            return;
        }
        for atom in self.undefined_named_atoms(target).into_iter().rev() {
            if !retain_nil || self.chain_may_define(target, atom) {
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
        self.delete_typed_slot(object, atom, slot);
    }

    /// Whether `receiver`'s prototype chain defines `atom`, asked only for an atom some
    /// prototype has held (`is_prototype_atom`, grown at every prototype's adoption and add):
    /// any other atom no chain defines.
    #[inline]
    fn chain_may_define(&self, receiver: Value, atom: Atom) -> bool {
        self.is_prototype_atom(atom) && self.prototype_chain_defines_atom(receiver, atom)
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
                    self.delete_typed_slot(receiver, atom, slot);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }
}
