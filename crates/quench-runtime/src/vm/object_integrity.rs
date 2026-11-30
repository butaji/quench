use super::object_descriptors::PropertyDescriptorRecord;
use super::property_key::PropertyKey;
use super::*;

mod property_deletion;
mod prototype_chain;
mod extensibility_integrity;
mod write_validation;
impl Vm {

    pub fn object_delete_property(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(source) {
            return Err(self.type_error(p, "delete target is not an object".into()));
        }
        let key = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if let Some(deleted) = self.plain_string_key_delete(source, key) {
            return Ok(deleted);
        }
        self.with_call_roots([source, key], |vm| {
            let key = vm.to_property_key(p, key)?;
            vm.delete_property_key(p, source, key)
        })
    }

    pub fn object_get_prototype_of(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        // An ordinary object's prototype is its own link; proxies and primitives decline to the
        // spec path below, unless the fast call already declined.
        if self.declined_fast.take() != Some(Native::ObjectGetPrototypeOf)
            && let Some(proto) = self.plain_object_get_prototype_of(std::slice::from_ref(&value))
        {
            return Ok(proto);
        }
        let _stack = self.enter_stack()?;
        if let Some((target, handler)) = self.proxy_parts(value) {
            if handler.is_null() {
                return Err(self.type_error(p, "cannot access a revoked proxy".into()));
            }
            let proxy = self.heap.root(value);
            let target = self.heap.root(target);
            let handler = self.heap.root(handler);
            let mut result_root = None;
            let outcome = (|| {
                let atom = self.trap_atom(ProxyTrap::GetPrototypeOf);
                let trap = self.get_property(p, self.heap.root_value(handler).unwrap(), atom)?;
                if trap.is_null() || trap.is_undefined() {
                    return self.object_get_prototype_of(p, self.heap.root_value(target).unwrap());
                }
                if !self.is_function(trap) {
                    return Err(
                        self.type_error(p, "proxy getPrototypeOf trap is not callable".into())
                    );
                }
                let result = self.call_value(
                    p,
                    trap,
                    self.heap.root_value(handler).unwrap(),
                    &[self.heap.root_value(target).unwrap()],
                )?;
                if !result.is_null() && !self.is_object_like(result) {
                    return Err(self.type_error(
                        p,
                        "proxy getPrototypeOf trap must return an object or null".into(),
                    ));
                }
                let result = self.heap.root(result);
                result_root = Some(result);
                let extensible =
                    self.object_is_extensible(p, &[self.heap.root_value(target).unwrap()])?;
                if !self.truthy(extensible) {
                    let target_prototype =
                        self.object_get_prototype_of(p, self.heap.root_value(target).unwrap())?;
                    if !self.same_value(target_prototype, self.heap.root_value(result).unwrap()) {
                        return Err(self.type_error(
                            p,
                            "proxy getPrototypeOf trap changed a non-extensible target".into(),
                        ));
                    }
                }
                Ok(self.heap.root_value(result).unwrap())
            })();
            for root in [Some(proxy), Some(target), Some(handler), result_root]
                .into_iter()
                .flatten()
            {
                self.heap.release_root(root);
            }
            return outcome;
        }
        let value = self.box_object_or_type_error(p, value)?;
        Ok(self
            .object_data(value)
            .map(|object| object.proto())
            .unwrap_or(Value::NULL))
    }

    pub(super) fn object_set_prototype_of(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        proto: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, target)?;
        if !proto.is_null() && !self.is_object_like(proto) {
            return Err(self.type_error(p, "Object prototype is not an object".into()));
        }
        if !self.is_object_like(target) {
            return Ok(target);
        }
        let target = self.heap.root(target);
        let outcome = (|| {
            if !self.set_prototype_of(p, self.heap.root_value(target).unwrap(), proto)? {
                return Err(self.type_error(p, "cannot set object prototype".into()));
            }
            Ok(self.heap.root_value(target).unwrap())
        })();
        self.heap.release_root(target);
        outcome
    }

    pub(super) fn object_prevent_extensions(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(source) {
            return Ok(source);
        }
        let source = self.heap.root(source);
        let outcome = (|| {
            if !self.prevent_extensions(p, self.heap.root_value(source).unwrap())? {
                return Err(self.type_error(p, "cannot prevent object extensions".into()));
            }
            Ok(self.heap.root_value(source).unwrap())
        })();
        self.heap.release_root(source);
        outcome
    }

    pub(super) fn object_is_extensible(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if let Some((target, handler)) = self.proxy_parts(source) {
            if handler.is_null() {
                return Err(self.type_error(p, "cannot access a revoked proxy".into()));
            }
            let proxy = self.heap.root(source);
            let target = self.heap.root(target);
            let handler = self.heap.root(handler);
            let outcome = (|| {
                let atom = self.trap_atom(ProxyTrap::IsExtensible);
                let trap = self.get_property(p, self.heap.root_value(handler).unwrap(), atom)?;
                if trap.is_null() || trap.is_undefined() {
                    return self.object_is_extensible(p, &[self.heap.root_value(target).unwrap()]);
                }
                if !self.is_function(trap) {
                    return Err(
                        self.type_error(p, "proxy isExtensible trap is not callable".into())
                    );
                }
                let result = self.call_value(
                    p,
                    trap,
                    self.heap.root_value(handler).unwrap(),
                    &[self.heap.root_value(target).unwrap()],
                )?;
                let result = self.truthy(result);
                let target_result =
                    self.object_is_extensible(p, &[self.heap.root_value(target).unwrap()])?;
                if self.truthy(target_result) != result {
                    return Err(
                        self.type_error(p, "proxy isExtensible trap disagreed with target".into())
                    );
                }
                Ok(Self::integrity_bool(result))
            })();
            for root in [proxy, target, handler] {
                self.heap.release_root(root);
            }
            return outcome;
        }
        Ok(Self::integrity_bool(
            self.object_data(source).is_some_and(Object::is_extensible),
        ))
    }

    pub(super) fn object_set_integrity(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        freeze: bool,
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if matches!(self.heap.get(source), Some(Cell::Proxy { .. } | Cell::TypedArray { .. }))
            || self.heap.wasm_gc(source).is_some()
            || self
            .object_data(source)
            .is_some_and(Object::is_module_namespace)
            || self.has_lazy_data_properties(source)
        {
            return self.set_integrity_level(p, source, freeze);
        }
        let target = source;
        if self.object_data(target).is_none() {
            return Ok(target);
        }
        if let Some(object) = self.object_data_mut(target) {
            object.set_extensible(false);
            if freeze {
                object.set_frozen(true);
            }
        }
        let mut atoms = self.own_named_keys(target);
        atoms.extend(self.array_integrity_atoms(target));
        let mut keys = atoms
            .into_iter()
            .map(PropertyKey::string)
            .collect::<Vec<_>>();
        keys.extend(
            self.object_data(target)
                .map(|data| self.shape_keys(data.shape()))
                .unwrap_or_default()
                .into_iter()
                .filter(|key| {
                    key.symbol_value()
                        .is_some_and(|symbol| !self.is_host_private_symbol(symbol))
                }),
        );
        self.update_property_attributes(target, &keys, |attributes| PropertyAttributes {
            configurable: false,
            writable: attributes.writable && !freeze,
            ..attributes
        });
        Ok(target)
    }

    pub(super) fn object_is_integrity_level(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        freeze: bool,
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.heap.is_function_value(source)
            || matches!(
                self.heap.get(source),
                Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
            )
            || self
            .object_data(source)
            .is_some_and(Object::is_module_namespace)
            || self.has_lazy_data_properties(source)
        {
            return self.test_integrity_level(p, source, freeze);
        }
        let target = source;
        let Some(data) = self.object_data(target) else {
            return Ok(Value::TRUE);
        };
        if data.is_extensible() {
            return Ok(Value::FALSE);
        }
        let named_ok = self.own_named_keys(target).into_iter().all(|atom| {
            let attributes = self
                .property_attributes(target, PropertyKey::string(atom))
                .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
            !attributes.configurable && (!freeze || !attributes.writable)
        });
        let arrays_ok = self.array_is_integrity_level(target, freeze);
        let shape_keys = self.shape_keys(data.shape());
        let symbols_ok = shape_keys
            .iter()
            .filter(|key| {
                key.symbol_value()
                    .is_some_and(|symbol| !self.is_host_private_symbol(symbol))
            })
            .all(|symbol| {
                let attributes = self
                    .property_attributes(target, *symbol)
                    .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
                !attributes.configurable && (!freeze || !attributes.writable)
            });
        Ok(Self::integrity_bool(named_ok && arrays_ok && symbols_ok))
    }

}
