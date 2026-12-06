//! lazy data property: definition.

use super::*;

impl Vm {
    /// The accessor of `holder`'s own property `key` while it is still a lazy data property.
    pub(super) fn lazy_data_accessor(&self, holder: Value, key: PropertyKey) -> Option<Value> {
        // A lazy data property's accessor is its getter and its setter, so a holder whose
        // shape holds no such accessor, and no indexed descriptor, has none.
        if let Some(object) = self.object_data(holder)
            && !object.has_indexed_descriptors()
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
        match self.core.heap.function(value) {
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::LazyDataProperty),
                env,
                ..
            }) => Some(*env),
            _ => None,
        }
    }

    pub(super) fn member_slot(&self, member: Value, slot: MemberSlot) -> Value {
        self.core
            .heap
            .environment_slot(member, slot as usize)
            .unwrap_or(Value::UNDEFINED)
    }

    /// A member's key as a property key: its string's atom, or the symbol itself.
    pub(super) fn lazy_member_key(&mut self, key: Value) -> Result<PropertyKey, JsError> {
        match self.core.heap.get(key).cloned() {
            _ if let Some(atom) = self.string_key_atom(key) => Ok(PropertyKey::string(atom)),
            _ if self.core.heap.is_symbol(key) => Ok(PropertyKey::symbol(key)),
            _ => Err(JsError(
                "lazy data property key is a string or symbol".into(),
            )),
        }
    }

    pub(super) fn group_slot(&self, group: Value, slot: GroupSlot) -> Value {
        self.core
            .heap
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
