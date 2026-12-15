//! object integrity builtins: property deletion.

use super::*;
use std::ops::ControlFlow;
use crate::staged::Strictness;

impl Vm {
    /// `delete atom` in the activation `owner` (`DeleteName`): its result.
    pub(in crate::vm) fn delete_name(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
    ) -> Result<Value, JsError> {
        if self.atom_name(atom).starts_with('\0') {
            return Ok(Value::TRUE);
        }
        let key = self.heap.alloc_string(self.atom_name(atom).into());
        let with_objects = self.with_objects_before_binding(self.owner_view(owner), atom);
        for object in with_objects.into_iter().rev() {
            if self.with_binding(p, object, key, atom)? {
                return self.object_delete_property(p, &[object, key]);
            }
        }
        if let Some(deleted) = self.delete_environment_binding(p, owner, atom) {
            return Ok(if deleted { Value::TRUE } else { Value::FALSE });
        }
        if self.realm.has_binding(atom) {
            return Ok(Value::FALSE);
        }
        self.object_delete_property(p, &[self.realm.globals, key])
    }

    pub(super) fn delete_property_key(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        self.with_call_roots([target, key], |vm| {
            vm.delete_property_key_rooted(p, target, key)
        })
    }

    /// `delete_property_key` with the target and key rooted.
    fn delete_property_key_rooted(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        if self.is_host_private_symbol(key)
            && matches!(self.heap.get(target), Some(Cell::Proxy { .. }))
        {
            return Ok(Value::TRUE);
        }
        if let Some((proxy_target, handler)) = self.proxy_parts(target) {
            self.require_live_proxy(p, handler)?;
            return self.with_call_roots([proxy_target, handler], |vm| {
                vm.delete_proxy_rooted(p, proxy_target, handler, key)
            });
        }
        if self.is_wasm_gc_object(target) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        let property_key = match self.delete_key_target(p, target, key)? {
            ControlFlow::Break(answer) => return Ok(answer),
            ControlFlow::Continue(property_key) => property_key,
        };
        Ok(self.delete_ordinary_property(target, property_key))
    }

    /// The ordinary deletion of `property_key` from `target`: an own data slot that is configurable
    /// is removed, an absent one deletes trivially except a string wrapper's index, and a
    /// non-configurable one stays.
    fn delete_ordinary_property(&mut self, target: Value, property_key: PropertyKey) -> Value {
        let Some((_, slot)) =
            self.object_property_slot(target, property_key)
                .filter(|(_, slot)| {
                    self.object_data(target)
                        .and_then(|object| self.heap.property_get(object, slot.index()))
                        .is_some()
                })
        else {
            return Value::boolean(self.string_wrapper_index(target, property_key).is_none());
        };
        if !self
            .property_attributes(target, property_key)
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES)
            .configurable
        {
            return Value::FALSE;
        }
        self.delete_shape_slot(target, slot, property_key);
        Value::TRUE
    }

    /// The `deleteProperty` of the proxy `target` with its handler and `key`, rooted: the trap is
    /// called (or the target asked), and a `true` answer must agree with the target.
    fn delete_proxy_rooted(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        handler: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        let trap_atom = self.trap_atom(ProxyTrap::DeleteProperty);
        let trap = self.get_property(p, handler, trap_atom)?;
        if trap.is_null() || trap.is_undefined() {
            return self.delete_property_key(p, target, key);
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy deleteProperty trap is not callable".into()));
        }
        let result = self.call_value(p, trap, handler, &[target, key])?;
        if !self.truthy(result) {
            return Ok(Value::FALSE);
        }
        self.validate_proxy_property_absence(p, target, key, ProxyTrap::DeleteProperty.name())?;
        Ok(Value::TRUE)
    }

    /// The answer to deleting `key` from the typed array `target` when `key` is a canonical numeric
    /// key: `false` for an index in range, `true` for any other index. `None` for a key that is no
    /// canonical numeric one.
    fn typed_array_delete_answer(&self, target: Value, key: &str) -> Option<Value> {
        match Self::typed_array_index_key(key) {
            super::super::object_descriptors::TypedArrayIndexKey::Index(index) => {
                let in_range = self
                    .typed_array_length(target)
                    .is_some_and(|length| index < length);
                Some(if in_range { Value::FALSE } else { Value::TRUE })
            }
            super::super::object_descriptors::TypedArrayIndexKey::Invalid => Some(Value::TRUE),
            super::super::object_descriptors::TypedArrayIndexKey::NotCanonical => None,
        }
    }

    /// The property `key` of `target` that a deletion addresses. A symbol is its own key. A string
    /// is interned, and the cases an ordinary deletion does not address answer at once with
    /// `Break`: `length` of an array, a typed array's index, and an element of an object's
    /// indexed store.
    fn delete_key_target(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<ControlFlow<Value, PropertyKey>, JsError> {
        if self.heap.is_symbol(key) {
            self.materialize_watched_lazy_member(p, target, PropertyKey::symbol(key))?;
            return Ok(ControlFlow::Continue(PropertyKey::symbol(key)));
        }
        let Some(key) = self.heap.string(key) else {
            unreachable!("ToPropertyKey returns a string or symbol")
        };
        let atom = self.intern_js_atom(&key);
        self.evaluate_deferred_namespace_for_key(p, target, Some(PropertyKey::string(atom)))?;
        self.materialize_watched_lazy_member(p, target, PropertyKey::string(atom))?;
        if let Some(answer) = self.exotic_delete_answer(target, key.host_string()) {
            return Ok(ControlFlow::Break(answer));
        }
        Ok(ControlFlow::Continue(PropertyKey::string(atom)))
    }

    /// The answer to deleting the string `name` from `target` where an ordinary deletion does not
    /// address it: `length` of an array, a typed array's index, and an element of an object's
    /// indexed store.
    fn exotic_delete_answer(&mut self, target: Value, name: &str) -> Option<Value> {
        if name == "length"
            && self.heap.array(target).is_some()
            && !self
                .object_data(target)
                .is_some_and(|object| object.is_arguments_object(self.heap.extras_arena()))
        {
            return Some(Value::FALSE);
        }
        if matches!(self.heap.get(target), Some(Cell::TypedArray { .. }))
            && let Some(answer) = self.typed_array_delete_answer(target, name)
        {
            return Some(answer);
        }
        let index = super::super::object_static::array_index(name)?;
        if self.is_element_store_owner(target) {
            return Some(self.delete_array_index(target, index as usize));
        }
        None
    }

    pub(in crate::vm) fn validate_proxy_property_absence(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        trap_name: &str,
    ) -> Result<(), JsError> {
        let descriptor = self.object_get_own_property_descriptor(p, &[target, key])?;
        if descriptor.is_undefined() {
            return Ok(());
        }
        let configurable = self.own_descriptor_record(descriptor).configurable;
        if configurable == Some(false) {
            return Err(self.type_error(
                p,
                format!("proxy {trap_name} trap cannot hide a non-configurable property"),
            ));
        }
        let extensible = self.object_is_extensible(p, &[target])?;
        if !self.truthy(extensible) {
            return Err(self.type_error(
                p,
                format!("proxy {trap_name} trap cannot hide a property of a non-extensible target"),
            ));
        }
        Ok(())
    }

    pub(in crate::vm) fn delete_reference_property(
        &mut self,
        p: &ResidualProgram,
        base: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        if base.is_null() || base.is_undefined() {
            return Err(self.type_error(p, "Cannot convert undefined or null to object".into()));
        }
        let target = self.box_object(base)?;
        self.object_delete_property(p, &[target, key])
    }

    pub(in crate::vm) fn delete_reference_property_mode<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        base: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        let result = self.delete_reference_property(p, base, key)?;
        if S::STRICT && !self.truthy(result) {
            // V8 names the object the delete reached: a primitive base by its wrapper.
            let target = self.box_object(base)?;
            let receiver = self.diagnostic_object_receiver(target);
            let key = self.detail_string(key);
            return Err(self.type_error(p, format!("Cannot delete property '{key}' of {receiver}")));
        }
        Ok(result)
    }
}
