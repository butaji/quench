//! object descriptor builtins: proxy descriptor.

use super::*;

impl Vm {
    pub(super) fn proxy_own_property_descriptor(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        let Some((target, handler)) = self.proxy_parts(proxy) else {
            unreachable!("Proxy descriptor dispatch")
        };
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let proxy = self.heap.root(proxy);
        let target = self.heap.root(target);
        let handler = self.heap.root(handler);
        let key = self.heap.root(key);
        let mut result_root = None;
        let mut target_descriptor_root = None;
        let outcome = (|| {
            let atom = self.trap_atom(ProxyTrap::GetOwnPropertyDescriptor);
            let trap = self.get_property(p, self.heap.root_value(handler).unwrap(), atom)?;
            if trap.is_null() || trap.is_undefined() {
                return self.object_get_own_property_descriptor(
                    p,
                    &[
                        self.heap.root_value(target).unwrap(),
                        self.heap.root_value(key).unwrap(),
                    ],
                );
            }
            if !self.is_function(trap) {
                return Err(self.type_error(
                    p,
                    "proxy getOwnPropertyDescriptor trap is not callable".into(),
                ));
            }
            let result = self.call_value(
                p,
                trap,
                self.heap.root_value(handler).unwrap(),
                &[
                    self.heap.root_value(target).unwrap(),
                    self.heap.root_value(key).unwrap(),
                ],
            )?;
            if !result.is_undefined() && !self.is_object_like(result) {
                return Err(self.type_error(
                    p,
                    "proxy getOwnPropertyDescriptor trap must return an object or undefined".into(),
                ));
            }
            let result = self.heap.root(result);
            result_root = Some(result);
            let current = self.object_get_own_property_descriptor(
                p,
                &[
                    self.heap.root_value(target).unwrap(),
                    self.heap.root_value(key).unwrap(),
                ],
            )?;
            let current = self.heap.root(current);
            target_descriptor_root = Some(current);
            if self.heap.root_value(result).unwrap().is_undefined() {
                let current = self.heap.root_value(current).unwrap();
                if current.is_undefined() {
                    return Ok(Value::UNDEFINED);
                }
                if !self.descriptor_flag(current, self.runtime_atoms.configurable) {
                    return Err(self.type_error(
                        p,
                        "proxy getOwnPropertyDescriptor trap cannot hide a target property".into(),
                    ));
                }
                let extensible =
                    self.object_is_extensible(p, &[self.heap.root_value(target).unwrap()])?;
                if !self.truthy(extensible) {
                    return Err(self.type_error(
                        p,
                        "proxy getOwnPropertyDescriptor trap cannot hide a target property".into(),
                    ));
                }
                return Ok(Value::UNDEFINED);
            }
            let extensible =
                self.object_is_extensible(p, &[self.heap.root_value(target).unwrap()])?;
            let extensible = self.truthy(extensible);
            let record = self.to_property_descriptor(p, self.heap.root_value(result).unwrap())?;
            let normalized = self.complete_property_descriptor(record)?;
            let record = self.own_descriptor_record(normalized);
            let current = self.heap.root_value(current).unwrap();
            let current = (!current.is_undefined()).then(|| self.own_descriptor_record(current));
            if !record.compatible_with(current, extensible, |left, right| {
                self.same_value(left, right)
            }) || (record.configurable == Some(false)
                && current.is_none_or(|current| {
                    current.configurable == Some(true)
                        || (record.writable == Some(false) && current.writable == Some(true))
                }))
            {
                return Err(self.type_error(
                    p,
                    "proxy getOwnPropertyDescriptor trap returned an incompatible descriptor"
                        .into(),
                ));
            }
            Ok(normalized)
        })();
        for root in [
            Some(proxy),
            Some(target),
            Some(handler),
            Some(key),
            result_root,
            target_descriptor_root,
        ]
        .into_iter()
        .flatten()
        {
            self.heap.release_root(root);
        }
        outcome
    }
}
