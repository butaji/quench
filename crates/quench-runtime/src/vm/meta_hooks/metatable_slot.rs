//! A table's metatable is a fact of its layout, as its prototype is: an own slot under a
//! private name that no guest key reaches (`next` and reflection skip private names), which an
//! add transition makes like any other property. So every frontend's objects share one object
//! model: the shape says whether an object has a metatable (`ShapeFacts::METATABLE`), the slot
//! holds it, and the collector traces it as any slot. A metatable is marked as one the same way,
//! by an own slot under a second private name.

use quench_rows::SlotIndex;
use super::super::property_key::PropertyKey;
use super::super::*;

/// The home of the private name a table keeps its metatable under (`metatable_key`). Real
/// private names have a class home, an object, so no guest private name has this one, and a
/// shape fact can be derived from the key alone (`ShapeFacts::key_facts`).
pub(in crate::vm) const METATABLE_HOME: Value = Value::NULL;
/// The home of the private name that marks an object as some table's metatable.
const METATABLE_ROLE_HOME: Value = Value::UNDEFINED;

impl Vm {
    /// The private name of a table's metatable slot; `None` before one was ever attached.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn metatable_key(&self) -> Option<PropertyKey> {
        self.atom
            .meta_hooks
            .metatable_atom
            .map(|atom| PropertyKey::private(METATABLE_HOME, atom))
    }

    fn metatable_role_key(&self) -> Option<PropertyKey> {
        self.atom
            .meta_hooks
            .metatable_atom
            .map(|atom| PropertyKey::private(METATABLE_ROLE_HOME, atom))
    }

    /// The atom both private names use, interned at the first attachment.
    fn ensure_metatable_atom(&mut self) -> Atom {
        if let Some(atom) = self.atom.meta_hooks.metatable_atom {
            return atom;
        }
        let atom = crate::vm::static_atoms::static_atom!("\0quench:metatable");
        self.atom.meta_hooks.metatable_atom = Some(atom);
        atom
    }

    /// The exact shape of the record `object` where the shape alone clears an absent element's store
    /// of every hook: a fixed (not dictionary) shape of ordinary access that keeps no metatable slot.
    /// A shape never gains a metatable in place (an attachment is an add transition), so an element
    /// store row may keep the shape as a site fact (`ElementFrame::lookup_clear_shape`) and trust
    /// any receiver of that exact shape whose prototype link is null. `None` for any other value.
    pub fn lookup_clear_shape(&self, object: Value) -> Option<u32> {
        let data = self.object_data(object)?;
        // The empty shape is clear already (`clear_lookup`): no fact to keep.
        let exact = data.exact_shape().raw();
        if exact == 0 {
            return None;
        }
        let shape = &self.shapes[data.shape().index()];
        let clear = !shape.facts.is_dictionary() && !shape.facts.metatable() && !data.has_exotic_access();
        clear.then_some(exact)
    }

    /// Whether `data`'s layout keeps a metatable slot: a fact of its shape. The slot may hold
    /// `null` after the metatable was removed, which every reader treats as none.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn has_metatable(&self, data: &Object) -> bool {
        let shape = &self.shapes[data.shape().index()];
        shape.facts.metatable()
            || (shape.facts.is_dictionary() && self.own_metatable_slot(data).is_some())
    }

    pub(in crate::vm) fn own_metatable_slot(&self, data: &Object) -> Option<SlotIndex> {
        self.property_shape_slot(data.shape(), self.metatable_key()?)
    }

    /// The metatable `data` keeps in its layout.
    #[inline]
    pub(in crate::vm) fn metatable_of(&self, data: &Object) -> Option<Value> {
        if !self.has_metatable(data) {
            return None;
        }
        let slot = self.own_metatable_slot(data)?;
        self.slot_data_value(data, slot)
            .filter(|value| !value.is_null() && !value.is_undefined())
    }

    /// Whether `data` was ever attached as a metatable.
    #[inline]
    pub(in crate::vm) fn is_metatable(&self, data: &Object) -> bool {
        self.metatable_role_key()
            .is_some_and(|key| self.property_shape_slot(data.shape(), key).is_some())
    }

    /// Writes `metatable` (`null` for none) into `target`'s metatable slot, adding the slot at
    /// the first attachment. A removal leaves the slot, so the layout stays the class's.
    pub(in crate::vm) fn write_metatable_slot(&mut self, target: Value, metatable: Value) {
        let key = PropertyKey::private(METATABLE_HOME, self.ensure_metatable_atom());
        let slot = self
            .object_data(target)
            .filter(|data| self.has_metatable(data))
            .and_then(|data| self.own_metatable_slot(data));
        match slot {
            Some(slot) => self.write_shape_slot(target, key, slot, metatable),
            None if metatable.is_null() => {}
            None => self.add_layout_slot(target, key, metatable),
        }
    }

    /// Overwrites an existing metatable slot in place when `target` keeps its shape.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn write_existing_metatable_slot(
        &mut self,
        target: Value,
        slot: SlotIndex,
        metatable: Value,
    ) {
        self.heap.property_set(target, slot.index(), metatable);
    }

    /// Adds private `key` to `object` at `value`: an add with none of a guest add's questions,
    /// as no guest key, hook or prototype names it.
    fn add_layout_slot(&mut self, object: Value, key: PropertyKey, value: Value) {
        let shape = self
            .object_data(object)
            .expect("a metatable slot is added to an object")
            .shape();
        self.append_private_slot(object, shape, key, value);
    }

    /// Marks `descriptor` a metatable, once. No cache depends on the mark: a store of a hook the
    /// mark guards (`is_meta_hook_write_atom`) is never cached, and the prototype a descriptor's
    /// `__index` gives its target invalidates as a prototype change (`sync_meta_prototype`).
    pub(in crate::vm) fn mark_descriptor_object(&mut self, descriptor: Value) {
        let atom = self.ensure_metatable_atom();
        if self
            .object_data(descriptor)
            .is_none_or(|data| self.is_metatable(data))
        {
            return;
        }
        self.add_layout_slot(descriptor, PropertyKey::private(METATABLE_ROLE_HOME, atom), Value::TRUE);
    }
}
