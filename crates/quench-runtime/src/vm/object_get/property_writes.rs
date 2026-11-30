//! Vm object get: property writes.

use super::*;

impl Vm {
    pub(in crate::vm) fn proxy_set(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        handler: Value,
        receiver: Value,
        property: PropertyKey,
        value: Value,
    ) -> Result<bool, JsError> {
        self.proxy_set_mode(p, target, handler, receiver, property, value, false)
    }

    pub(in crate::vm) fn proxy_set_mode(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        handler: Value,
        receiver: Value,
        property: PropertyKey,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        if self.handler_lacks_trap(handler, ProxyTrap::Set) && !matches!(property, PropertyKey::Private(..)) {
            return self.proxy_set_target(p, target, receiver, property, value, strict);
        }
        let key = self.proxy_key_value(p, property)?;
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let target = self.heap.root(target);
        let handler = self.heap.root(handler);
        let receiver = self.heap.root(receiver);
        let key = self.heap.root(key);
        let value = self.heap.root(value);
        let outcome = (|| {
            let trap = self.proxy_trap(p, self.heap.root_value(handler).unwrap(), self.trap_atom(ProxyTrap::Set))?;
            if trap.is_null() || trap.is_undefined() {
                let (delegate_target, receiver, value) = (
                    self.heap.root_value(target).unwrap(),
                    self.heap.root_value(receiver).unwrap(),
                    self.heap.root_value(value).unwrap(),
                );
                return self.proxy_set_target(p, delegate_target, receiver, property, value, strict);
            }
            if !self.is_function(trap) {
                return Err(self.type_error(p, "proxy set trap is not callable".into()));
            }
            let result = self.call_value(
                p,
                trap,
                self.heap.root_value(handler).unwrap(),
                &[
                    self.heap.root_value(target).unwrap(),
                    self.heap.root_value(key).unwrap(),
                    self.heap.root_value(value).unwrap(),
                    self.heap.root_value(receiver).unwrap(),
                ],
            )?;
            let (target, key, value) = (self.heap.root_value(target).unwrap(), self.heap.root_value(key).unwrap(), self.heap.root_value(value).unwrap());
            let accepted = self.truthy(result);
            self.validate_proxy_store(p, target, key, value, strict, result)?;
            Ok(accepted)
        })();
        for root in [target, handler, receiver, key, value] {
            self.heap.release_root(root);
        }
        outcome
    }
}
