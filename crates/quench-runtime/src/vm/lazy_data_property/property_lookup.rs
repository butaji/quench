//! lazy data property: property lookup.

use super::*;
use crate::api::DescriptorFields;

impl Vm {
    /// Whether `holder`'s own property `key` is still a lazy data property: its group has not
    /// materialized and script has not replaced it.
    pub(in crate::vm) fn is_pending_lazy_data_property(
        &self,
        holder: Value,
        key: PropertyKey,
    ) -> bool {
        self.lazy_data_accessor(holder, key).is_some()
    }

    /// Whether script's writes and deletes of `holder`'s still-pending member `key` must
    /// materialize its group first: a binding stands for it, or its group materializes on
    /// writes (`GroupSlot::MaterializesOnWrite`).
    pub(in crate::vm) fn watched_lazy_member(&self, holder: Value, key: PropertyKey) -> bool {
        self.lazy_data_accessor(holder, key)
            .and_then(|accessor| self.lazy_member(accessor))
            .is_some_and(|member| {
                !self
                    .member_slot(member, MemberSlot::Listeners)
                    .is_undefined()
                    || self.group_slot(
                        self.member_slot(member, MemberSlot::Group),
                        GroupSlot::MaterializesOnWrite,
                    ) == Value::TRUE
            })
    }

    /// The pending value a binding of `holder`'s member `key` holds while the member is still a
    /// lazy data property, registering `listener` to receive `index` and the member's value when
    /// its group materializes. `None` when the member is not pending.
    pub(in crate::vm) fn pending_lazy_data_property(
        &mut self,
        holder: Value,
        key: PropertyKey,
        listener: Value,
        index: u32,
    ) -> Option<Value> {
        let accessor = self.lazy_data_accessor(holder, key)?;
        let member = self.lazy_member(accessor)?;
        let mut entries = match self.member_slot(member, MemberSlot::Listeners) {
            listeners if listeners.is_undefined() => Vec::new(),
            listeners => self
                .heap
                .array_elements(listeners)
                .map(|elements| elements.to_vec(self.heap.element_arena()))
                .unwrap_or_default(),
        };
        entries.extend([listener, Value::number(f64::from(index))]);
        let listeners =
            self.with_call_roots([accessor, member, listener], |vm| vm.new_array(entries));
        if let Some(slot) = self
            .heap
            .environment_slot_mut(member, MemberSlot::Listeners as usize)
        {
            *slot = listeners;
        }
        Some(accessor)
    }

    pub(in crate::vm) fn has_lazy_data_properties(&self, holder: Value) -> bool {
        self.lazy_data_properties(holder).next().is_some()
    }

    /// Removes a pending member the initializer redefines, as `[[Delete]]` of a configurable
    /// own property does.
    pub(super) fn remove_lazy_data_property(&mut self, holder: Value, key: PropertyKey) {
        if let Some((_, slot)) = self.object_property_slot(holder, key) {
            self.heap.property_set(holder, slot.index(), Value::DELETED);
            self.delete_shape_property(holder, key);
        }
    }

    /// Turns a lazy member into a writable data property holding `value` in place.
    pub(in crate::vm) fn replace_lazy_data_property(
        &mut self,
        holder: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<bool, JsError> {
        let record = DescriptorFields::<Value> {
            value: Some(value),
            writable: Some(true),
            enumerable: None,
            configurable: None,
            get: None,
            set: None,
        };
        if self.heap.array(holder).is_some()
            && let PropertyKey::String(atom) = key
            && let Some(index) = super::super::object_static::array_index(self.atom_name(atom))
        {
            return self.define_array_property(holder, index as usize, record);
        }
        self.define_ordinary_property_key(holder, key, record)
    }
}
