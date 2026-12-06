use super::object_descriptors::PropertyDescriptorRecord;
use super::property_key::PropertyKey;
use super::*;

mod extensibility_integrity;
mod property_deletion;
mod prototype_chain;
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

    /// `[[GetPrototypeOf]]` of the proxy `proxy` with its target and handler: its trap is called
    /// (or the target asked), and a non-extensible target must keep the prototype it reports.
    fn proxy_get_prototype_of(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
        target: Value,
        handler: Value,
    ) -> Result<Value, JsError> {
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let proxy = self.core.heap.root(proxy);
        let target = self.core.heap.root(target);
        let handler = self.core.heap.root(handler);
        let mut result_root = None;
        let outcome = self.proxy_prototype_rooted(p, target, handler, &mut result_root);
        for root in [Some(proxy), Some(target), Some(handler), result_root]
            .into_iter()
            .flatten()
        {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// `proxy_get_prototype_of` with the target and handler rooted; the trap's result is left in
    /// `result_root` for the caller to release.
    fn proxy_prototype_rooted(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        handler: crate::heap::RootId,
        result_root: &mut Option<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        let atom = self.trap_atom(ProxyTrap::GetPrototypeOf);
        let trap = self.get_property(p, self.core.heap.root_value(handler).unwrap(), atom)?;
        if trap.is_null() || trap.is_undefined() {
            return self.object_get_prototype_of(p, self.core.heap.root_value(target).unwrap());
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy getPrototypeOf trap is not callable".into()));
        }
        let result = self.call_value(
            p,
            trap,
            self.core.heap.root_value(handler).unwrap(),
            &[self.core.heap.root_value(target).unwrap()],
        )?;
        if !result.is_null() && !self.is_object_like(result) {
            return Err(self.type_error(
                p,
                "proxy getPrototypeOf trap must return an object or null".into(),
            ));
        }
        let result = self.core.heap.root(result);
        *result_root = Some(result);
        let extensible =
            self.object_is_extensible(p, &[self.core.heap.root_value(target).unwrap()])?;
        if !self.truthy(extensible) {
            self.check_nonextensible_prototype(p, target, result)?;
        }
        Ok(self.core.heap.root_value(result).unwrap())
    }

    /// The check of a trap's prototype `result` (rooted) against a non-extensible target (rooted):
    /// the target's own prototype must be that one.
    fn check_nonextensible_prototype(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        result: crate::heap::RootId,
    ) -> Result<(), JsError> {
        let target_prototype =
            self.object_get_prototype_of(p, self.core.heap.root_value(target).unwrap())?;
        if !self.same_value(target_prototype, self.core.heap.root_value(result).unwrap()) {
            return Err(self.type_error(
                p,
                "proxy getPrototypeOf trap changed a non-extensible target".into(),
            ));
        }
        Ok(())
    }

    pub fn object_get_prototype_of(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        // An ordinary object's prototype is its own link; proxies and primitives decline to the
        // spec path below, unless the fast call already declined.
        if self.job_queue.declined_fast.take() != Some(Native::ObjectGetPrototypeOf)
            && let Some(proto) = self.plain_object_get_prototype_of(std::slice::from_ref(&value))
        {
            return Ok(proto);
        }
        let _stack = self.enter_stack()?;
        if let Some((target, handler)) = self.proxy_parts(value) {
            return self.proxy_get_prototype_of(p, value, target, handler);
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
        let target = self.core.heap.root(target);
        let outcome = (|| {
            if !self.set_prototype_of(p, self.core.heap.root_value(target).unwrap(), proto)? {
                return Err(self.type_error(p, "cannot set object prototype".into()));
            }
            Ok(self.core.heap.root_value(target).unwrap())
        })();
        self.core.heap.release_root(target);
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
        let source = self.core.heap.root(source);
        let outcome = (|| {
            if !self.prevent_extensions(p, self.core.heap.root_value(source).unwrap())? {
                return Err(self.type_error(p, "cannot prevent object extensions".into()));
            }
            Ok(self.core.heap.root_value(source).unwrap())
        })();
        self.core.heap.release_root(source);
        outcome
    }

    #[quench_macros::test_visible]
    pub(super) fn object_is_extensible(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if let Some((target, handler)) = self.proxy_parts(source) {
            return self.proxy_is_extensible(p, source, target, handler);
        }
        Ok(Self::integrity_bool(
            self.object_data(source).is_some_and(Object::is_extensible),
        ))
    }

    /// `IsExtensible` of the proxy `proxy` with its target and handler: its trap is called (or the
    /// target asked), and its answer must agree with the target's.
    fn proxy_is_extensible(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
        target: Value,
        handler: Value,
    ) -> Result<Value, JsError> {
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        self.with_proxy_roots(proxy, target, handler, |vm, target, handler| {
            vm.proxy_extensibility_rooted(p, target, handler)
        })
    }

    /// Runs `outcome` with the proxy's `proxy`, `target` and `handler` rooted, then releases the
    /// three roots in that order.
    fn with_proxy_roots<R>(
        &mut self,
        proxy: Value,
        target: Value,
        handler: Value,
        outcome: impl FnOnce(&mut Self, crate::heap::RootId, crate::heap::RootId) -> R,
    ) -> R {
        let proxy = self.core.heap.root(proxy);
        let target = self.core.heap.root(target);
        let handler = self.core.heap.root(handler);
        let result = outcome(self, target, handler);
        for root in [proxy, target, handler] {
            self.core.heap.release_root(root);
        }
        result
    }

    /// `proxy_is_extensible` with the target and handler rooted.
    fn proxy_extensibility_rooted(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        handler: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        let atom = self.trap_atom(ProxyTrap::IsExtensible);
        let trap = self.get_property(p, self.core.heap.root_value(handler).unwrap(), atom)?;
        if trap.is_null() || trap.is_undefined() {
            return self.object_is_extensible(p, &[self.core.heap.root_value(target).unwrap()]);
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy isExtensible trap is not callable".into()));
        }
        let result = self.call_value(
            p,
            trap,
            self.core.heap.root_value(handler).unwrap(),
            &[self.core.heap.root_value(target).unwrap()],
        )?;
        let result = self.truthy(result);
        let target_result =
            self.object_is_extensible(p, &[self.core.heap.root_value(target).unwrap()])?;
        if self.truthy(target_result) != result {
            return Err(self.type_error(p, "proxy isExtensible trap disagreed with target".into()));
        }
        Ok(Self::integrity_bool(result))
    }

    #[quench_macros::test_visible]
    pub(super) fn object_set_integrity(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        freeze: bool,
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if matches!(
            self.core.heap.get(source),
            Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
        ) || self.core.heap.wasm_gc(source).is_some()
            || self
                .object_data(source)
                .is_some_and(Object::is_module_namespace)
            || self.has_lazy_data_properties(source)
        {
            return self.set_integrity_level(p, source, freeze);
        }
        if self.object_data(source).is_none() {
            return Ok(source);
        }
        self.seal_ordinary_object(source, freeze);
        Ok(source)
    }

    /// Makes the ordinary object `target` non-extensible, then each of its own properties
    /// non-configurable, and non-writable too when `freeze`.
    fn seal_ordinary_object(&mut self, target: Value, freeze: bool) {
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
    }

    #[quench_macros::test_visible]
    pub(super) fn object_is_integrity_level(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        freeze: bool,
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.core.heap.is_function_value(source)
            || matches!(
                self.core.heap.get(source),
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
        let shape = data.shape();
        Ok(Self::integrity_bool(
            self.ordinary_integrity_level_holds(target, shape, freeze),
        ))
    }

    /// Whether each own property of the non-extensible ordinary object `target`, of shape `shape`,
    /// is non-configurable, and non-writable too when `freeze`.
    fn ordinary_integrity_level_holds(&self, target: Value, shape: u32, freeze: bool) -> bool {
        let named_ok = self.own_named_keys(target).into_iter().all(|atom| {
            let attributes = self
                .property_attributes(target, PropertyKey::string(atom))
                .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
            !attributes.configurable && (!freeze || !attributes.writable)
        });
        let arrays_ok = self.array_is_integrity_level(target, freeze);
        let shape_keys = self.shape_keys(shape);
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
        named_ok && arrays_ok && symbols_ok
    }
}
