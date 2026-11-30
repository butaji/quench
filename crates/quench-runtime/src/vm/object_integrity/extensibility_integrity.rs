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
            if handler.is_null() {
                return Err(self.type_error(p, "cannot access a revoked proxy".into()));
            }
            let proxy = self.heap.root(source);
            let target = self.heap.root(target);
            let handler = self.heap.root(handler);
            let outcome = (|| {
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
            })();
            for root in [proxy, target, handler] {
                self.heap.release_root(root);
            }
            return outcome;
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

    pub(in crate::vm) fn set_integrity_level(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        freeze: bool,
    ) -> Result<Value, JsError> {
        let object = self.heap.root(object);
        let mut keys = Vec::new();
        let outcome = (|| {
            let target = self.heap.root_value(object).unwrap();
            self.object_prevent_extensions(p, &[target])?;
            let target = self.heap.root_value(object).unwrap();
            keys = self
                .object_own_key_values(p, target)?
                .into_iter()
                .map(|key| self.heap.root(key))
                .collect();
            for &key in &keys {
                let is_data = if freeze {
                    let target = self.heap.root_value(object).unwrap();
                    let property = self.heap.root_value(key).unwrap();
                    let current =
                        self.object_get_own_property_descriptor(p, &[target, property])?;
                    if current.is_undefined() {
                        continue;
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
            }
            Ok(self.heap.root_value(object).unwrap())
        })();
        for root in keys {
            self.heap.release_root(root);
        }
        self.heap.release_root(object);
        outcome
    }

    pub(super) fn test_integrity_level(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        freeze: bool,
    ) -> Result<Value, JsError> {
        let object = self.heap.root(object);
        let mut keys = Vec::new();
        let outcome = (|| {
            let target = self.heap.root_value(object).unwrap();
            let extensible = self.object_is_extensible(p, &[target])?;
            if self.truthy(extensible) {
                return Ok(Value::FALSE);
            }
            let target = self.heap.root_value(object).unwrap();
            keys = self
                .object_own_key_values(p, target)?
                .into_iter()
                .map(|key| self.heap.root(key))
                .collect();
            for &key in &keys {
                let target = self.heap.root_value(object).unwrap();
                let property = self.heap.root_value(key).unwrap();
                let current = self.object_get_own_property_descriptor(p, &[target, property])?;
                if current.is_undefined() {
                    continue;
                }
                let record = self.own_descriptor_record(current);
                if record.configurable == Some(true)
                    || (freeze && record.has_data_fields() && record.writable == Some(true))
                {
                    return Ok(Value::FALSE);
                }
            }
            Ok(Value::TRUE)
        })();
        for root in keys {
            self.heap.release_root(root);
        }
        self.heap.release_root(object);
        outcome
    }
}
