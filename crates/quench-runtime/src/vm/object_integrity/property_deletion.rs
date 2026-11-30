//! object integrity builtins: property deletion.

use super::*;

impl Vm {
    pub(in crate::vm) fn delete_name(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Result<Value, JsError> {
        if self.atom_name(atom).starts_with('\0') {
            return Ok(Value::TRUE);
        }
        let frame = self.frames.len().saturating_sub(1);
        let key = self.heap.alloc_string(self.atom_name(atom).into());
        let with_objects = self.with_objects_before_binding(self.frame_caller(frame), atom);
        for object in with_objects.into_iter().rev() {
            if self.with_binding(p, object, key, atom)? {
                return self.object_delete_property(p, &[object, key]);
            }
        }
        if let Some(deleted) = self.delete_environment_binding(p, frame, atom) {
            return Ok(if deleted { Value::TRUE } else { Value::FALSE });
        }
        if self.realm.global_lexical_bindings.contains_key(&atom) {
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
            if vm.is_host_private_symbol(key)
                && matches!(vm.heap.get(target), Some(Cell::Proxy { .. }))
            {
                return Ok(Value::TRUE);
            }
            if let Some((target, handler)) = vm.proxy_parts(target) {
                if handler.is_null() {
                    return Err(vm.type_error(p, "cannot access a revoked proxy".into()));
                }
                return vm.with_call_roots([target, handler], |vm| {
                    let trap_atom = vm.trap_atom(ProxyTrap::DeleteProperty);
                    let trap = vm.get_property(p, handler, trap_atom)?;
                    if trap.is_null() || trap.is_undefined() {
                        return vm.delete_property_key(p, target, key);
                    }
                    if !vm.is_function(trap) {
                        return Err(
                            vm.type_error(p, "proxy deleteProperty trap is not callable".into())
                        );
                    }
                    let result = vm.call_value(p, trap, handler, &[target, key])?;
                    if !vm.truthy(result) {
                        return Ok(Value::FALSE);
                    }
                    vm.validate_proxy_property_absence(p, target, key, ProxyTrap::DeleteProperty.name())?;
                    Ok(Value::TRUE)
                });
            }
            if vm.is_wasm_gc_object(target) {
                return Err(vm.wasm_gc_opaque_error(p));
            }
            let property_key = if vm.heap.is_symbol(key) {
                vm.materialize_watched_lazy_member(p, target, PropertyKey::symbol(key))?;
                PropertyKey::symbol(key)
            } else {
                let Some(key) = vm.heap.string(key).cloned() else {
                    unreachable!("ToPropertyKey returns a string or symbol")
                };
                let atom = vm.intern_js_atom(&key);
                vm.evaluate_deferred_namespace_for_key(p, target, Some(PropertyKey::string(atom)))?;
                vm.materialize_watched_lazy_member(p, target, PropertyKey::string(atom))?;
                if key.host_string() == "length" && vm.heap.array(target).is_some()
                    && !vm.object_data(target).is_some_and(Object::is_arguments_object)
                {
                    return Ok(Value::FALSE);
                }
                if matches!(vm.heap.get(target), Some(Cell::TypedArray { .. })) {
                    match Self::typed_array_index_key(key.host_string()) {
                        super::super::object_descriptors::TypedArrayIndexKey::Index(index) => {
                            return Ok(
                                if vm
                                    .typed_array_length(target)
                                    .is_some_and(|length| index < length)
                                {
                                    Value::FALSE
                                } else {
                                    Value::TRUE
                                },
                            );
                        }
                        super::super::object_descriptors::TypedArrayIndexKey::Invalid => {
                            return Ok(Value::TRUE);
                        }
                        super::super::object_descriptors::TypedArrayIndexKey::NotCanonical => {}
                    }
                }
                if let Some(index) =
                    super::super::object_static::array_index(key.host_string()).map(|index| index as usize)
                    && vm.heap.array(target).is_some()
                {
                    return Ok(vm.delete_array_index(target, index));
                }
                PropertyKey::string(atom)
            };
            let Some((_, slot)) =
                vm.object_property_slot(target, property_key)
                    .filter(|(_, slot)| {
                        vm.object_data(target)
                            .and_then(|object| vm.heap.property_get(object, *slot))
                            .is_some()
                    })
            else {
                return Ok(Value::boolean(vm.string_wrapper_index(target, property_key).is_none()));
            };
            if !vm
                .property_attributes(target, property_key)
                .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES)
                .configurable
            {
                return Ok(Value::FALSE);
            }
            vm.delete_shape_slot(target, slot, property_key);
            Ok(Value::TRUE)
        })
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

    pub(in crate::vm) fn delete_reference_property_mode(
        &mut self, p: &ResidualProgram, base: Value, key: Value, strict: bool,
    ) -> Result<Value, JsError> {
        let result = self.delete_reference_property(p, base, key)?;
        if strict && !self.truthy(result) {
            return Err(self.type_error(p, "Cannot delete property in strict mode".into()));
        }
        Ok(result)
    }
}
