//! object integrity builtins: extensibility integrity.

use super::*;

impl Vm {
    pub(in crate::vm) fn integrity_bool(value: bool) -> Value {
        if value { Value::TRUE } else { Value::FALSE }
    }

    pub(in crate::vm) fn prevent_extensions(
        &mut self,
        p: &ResidualProgram,
        source: Value,
    ) -> Result<bool, JsError> {
        let _stack = self.enter_stack()?;
        if let Some((target, handler)) = self.proxy_parts(source) {
            return self.proxy_prevent_extensions(p, source, target, handler);
        }
        if self.is_wasm_gc_object(source) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        // An object that gains keys when its lazy members materialize gains them first.
        self.complete_lazy_keys(p, source)?;
        if self.typed_array_length_is_variable(source) {
            return Ok(false);
        }
        self.object_data_mut(source)
            .expect("PreventExtensions target is an object")
            .set_extensible(false);
        Ok(true)
    }

    /// `[[PreventExtensions]]` of the proxy `proxy` with its target and handler: its trap is called
    /// (or the target asked), and the target must end non-extensible.
    fn proxy_prevent_extensions(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
        target: Value,
        handler: Value,
    ) -> Result<bool, JsError> {
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let proxy = self.heap.root(proxy);
        let target = self.heap.root(target);
        let handler = self.heap.root(handler);
        let outcome = self.proxy_prevent_rooted(p, target, handler);
        for root in [proxy, target, handler] {
            self.heap.release_root(root);
        }
        outcome
    }

    /// `proxy_prevent_extensions` with the target and handler rooted.
    fn proxy_prevent_rooted(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        handler: crate::heap::RootId,
    ) -> Result<bool, JsError> {
        let atom = self.trap_atom(ProxyTrap::PreventExtensions);
        let trap = self.get_property(p, self.heap.root_value(handler).unwrap(), atom)?;
        if trap.is_null() || trap.is_undefined() {
            return self.prevent_extensions(p, self.heap.root_value(target).unwrap());
        }
        if !self.is_function(trap) {
            return Err(
                self.type_error(p, "proxy preventExtensions trap is not callable".into())
            );
        }
        let result = self.call_value(
            p,
            trap,
            self.heap.root_value(handler).unwrap(),
            &[self.heap.root_value(target).unwrap()],
        )?;
        if !self.truthy(result) {
            return Ok(false);
        }
        let extensible =
            self.object_is_extensible(p, &[self.heap.root_value(target).unwrap()])?;
        if self.truthy(extensible) {
            return Err(self.type_error(
                p,
                "proxy preventExtensions trap did not make target non-extensible".into(),
            ));
        }
        Ok(true)
    }

    pub(in crate::vm) fn set_integrity_level(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        freeze: bool,
    ) -> Result<Value, JsError> {
        let object = self.heap.root(object);
        let mut keys = Vec::new();
        let outcome = self.set_integrity_rooted(p, object, freeze, &mut keys);
        for root in keys {
            self.heap.release_root(root);
        }
        self.heap.release_root(object);
        outcome
    }

    /// `set_integrity_level` with the object rooted: it is made non-extensible, and each of its own
    /// keys is sealed. The key roots are left in `keys` for the caller.
    fn set_integrity_rooted(
        &mut self,
        p: &ResidualProgram,
        object: crate::heap::RootId,
        freeze: bool,
        keys: &mut Vec<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        let target = self.heap.root_value(object).unwrap();
        self.object_prevent_extensions(p, &[target])?;
        let target = self.heap.root_value(object).unwrap();
        *keys = self
            .object_own_key_values(p, target)?
            .into_iter()
            .map(|key| self.heap.root(key))
            .collect();
        for &key in keys.iter() {
            self.seal_integrity_key(p, object, key, freeze)?;
        }
        Ok(self.heap.root_value(object).unwrap())
    }

    /// Defines the own property `key` of the rooted `object` non-configurable, and for a freeze
    /// non-writable when it is a data property. An absent key is left alone.
    fn seal_integrity_key(
        &mut self,
        p: &ResidualProgram,
        object: crate::heap::RootId,
        key: crate::heap::RootId,
        freeze: bool,
    ) -> Result<(), JsError> {
        let is_data = if freeze {
            let target = self.heap.root_value(object).unwrap();
            let property = self.heap.root_value(key).unwrap();
            let current =
                self.object_get_own_property_descriptor(p, &[target, property])?;
            if current.is_undefined() {
                return Ok(());
            }
            self.own_descriptor_record(current).has_data_fields()
        } else {
            false
        };
        let record = PropertyDescriptorRecord {
            value: None,
            writable: is_data.then_some(false),
            enumerable: None,
            configurable: Some(false),
            getter: None,
            setter: None,
        };
        let target = self.heap.root_value(object).unwrap();
        let property = self.heap.root_value(key).unwrap();
        self.define_property_or_throw(p, target, property, record)?;
        Ok(())
    }

    pub(super) fn test_integrity_level(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        freeze: bool,
    ) -> Result<Value, JsError> {
        let object = self.heap.root(object);
        let mut keys = Vec::new();
        let outcome = self.test_integrity_rooted(p, object, freeze, &mut keys);
        for root in keys {
            self.heap.release_root(root);
        }
        self.heap.release_root(object);
        outcome
    }

    /// `test_integrity_level` with the object rooted: it must be non-extensible, and each of its own
    /// keys must be non-configurable (and non-writable for a freeze). The key roots are left in
    /// `keys` for the caller.
    fn test_integrity_rooted(
        &mut self,
        p: &ResidualProgram,
        object: crate::heap::RootId,
        freeze: bool,
        keys: &mut Vec<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        let target = self.heap.root_value(object).unwrap();
        let extensible = self.object_is_extensible(p, &[target])?;
        if self.truthy(extensible) {
            return Ok(Value::FALSE);
        }
        let target = self.heap.root_value(object).unwrap();
        *keys = self
            .object_own_key_values(p, target)?
            .into_iter()
            .map(|key| self.heap.root(key))
            .collect();
        for &key in keys.iter() {
            if self.key_breaks_integrity_level(p, object, key, freeze)? {
                return Ok(Value::FALSE);
            }
        }
        Ok(Value::TRUE)
    }

    /// Whether the own property `key` of the rooted `object` is one an integrity level does not
    /// allow: configurable, or writable for a freeze. An absent key allows it.
    fn key_breaks_integrity_level(
        &mut self,
        p: &ResidualProgram,
        object: crate::heap::RootId,
        key: crate::heap::RootId,
        freeze: bool,
    ) -> Result<bool, JsError> {
        let target = self.heap.root_value(object).unwrap();
        let property = self.heap.root_value(key).unwrap();
        let current = self.object_get_own_property_descriptor(p, &[target, property])?;
        if current.is_undefined() {
            return Ok(false);
        }
        let record = self.own_descriptor_record(current);
        Ok(record.configurable == Some(true)
            || (freeze && record.has_data_fields() && record.writable == Some(true)))
    }
}
