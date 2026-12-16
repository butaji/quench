//! lazy data property: definition.

use super::*;

impl Vm {
    /// The accessor of `holder`'s own property `key` while it is still a lazy data property.
    pub(super) fn lazy_data_accessor(&self, holder: Value, key: PropertyKey) -> Option<Value> {
        // A lazy data property's accessor is its getter and its setter, so a holder whose
        // shape holds no such accessor, and no indexed descriptor, has none.
        if let Some(object) = self.object_data(holder)
            && !object.has_indexed_descriptors(&self.heap.extras_arena)
            && !self.shape_may_have_accessor_pairs(object.shape())
        {
            return None;
        }
        let attributes = self.property_attributes(holder, key)?;
        let getter = attributes.getter.filter(|_| attributes.accessor)?;
        self.lazy_member(getter).map(|_| getter)
    }

    /// The member environment of `value` when it is a lazy data property's accessor.
    pub(in crate::vm) fn lazy_member(&self, value: Value) -> Option<Value> {
        match self.heap.function(value) {
            Some(record) if record.kind() == FunctionKind::Native(Native::LazyDataProperty) => {
                Some(record.env)
            }
            _ => None,
        }
    }

    /// Only successfully defined members can be observed. A guest number is
    /// rejected at definition, so a numeric slot always names an interned atom.
    pub(super) fn lazy_member_key(&mut self, member: Value) -> Result<PropertyKey, JsError> {
        let key = self.member_slot(member, MemberSlot::Key);
        match key.as_number() {
            Some(id) => Ok(PropertyKey::string(Atom::from_raw(id as u32))),
            None => self.definition_key(key),
        }
    }

    /// The keys of `group`'s members still pending on its holder, in definition order: the
    /// group names its members, so materializing it reads them without scanning its holder,
    /// which a group of the global object would otherwise walk whole on every materialization.
    pub(super) fn lazy_group_keys(&mut self, group: Value) -> Result<Vec<PropertyKey>, JsError> {
        let holder = self.group_slot(group, GroupSlot::Holder);
        let count = self
            .group_slot(group, GroupSlot::Members)
            .as_number()
            .map_or(0, |count| count as usize);
        let mut keys = Vec::with_capacity(count);
        for index in 0..count {
            // The first member's key is the group's own member prefix.
            let position = match index {
                0 => MemberSlot::Key as usize,
                _ => GroupSlot::COUNT + index - 1,
            };
            let slot = self
                .heap
                .environment_slot(group, position)
                .unwrap_or(Value::UNDEFINED);
            let key = match slot.as_number() {
                Some(id) => PropertyKey::string(Atom::from_raw(id as u32)),
                None => self.definition_key(slot)?,
            };
            if self.lazy_data_group(holder, key) == Some(group) {
                keys.push(key);
            }
        }
        Ok(keys)
    }

    pub(super) fn member_slot(&self, member: Value, slot: MemberSlot) -> Value {
        self.heap
            .environment_slot(member, slot as usize)
            .unwrap_or(Value::UNDEFINED)
    }

    pub(super) fn group_slot(&self, group: Value, slot: GroupSlot) -> Value {
        self.heap
            .environment_slot(group, slot as usize)
            .unwrap_or(Value::UNDEFINED)
    }

    /// `[[Get]]` of `key` on `holder` with `receiver`, for either kind of member key.
    pub(super) fn get_lazy_key(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: PropertyKey,
        receiver: Value,
    ) -> Result<Value, JsError> {
        match key {
            PropertyKey::String(atom) => self.get_property_with_receiver(p, holder, atom, receiver),
            PropertyKey::Symbol(symbol) => {
                self.get_symbol_property_with_receiver(p, holder, symbol, receiver)
            }
            PropertyKey::Private(..) => {
                Err(JsError("lazy data property key is not private".into()))
            }
        }
    }

    /// The group of `holder`'s own property `key` while it is still a lazy data property.
    pub(super) fn lazy_data_group(&self, holder: Value, key: PropertyKey) -> Option<Value> {
        let member = self.lazy_member(self.lazy_data_accessor(holder, key)?)?;
        Some(self.member_slot(member, MemberSlot::Group))
    }
}
