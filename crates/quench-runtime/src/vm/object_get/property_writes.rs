//! Vm object get: property writes.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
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
        if self.handler_lacks_trap(handler, ProxyTrap::Set)
            && !matches!(property, PropertyKey::Private(..))
        {
            return self.proxy_set_target(p, target, receiver, property, value, strict);
        }
        let key = self.proxy_key_value(p, property)?;
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let target = self.core.heap.root(target);
        let handler = self.core.heap.root(handler);
        let receiver = self.core.heap.root(receiver);
        let key = self.core.heap.root(key);
        let value = self.core.heap.root(value);
        let roots = [target, handler, receiver, key, value];
        let outcome = self.proxy_set_rooted(p, roots, property, strict);
        for root in roots {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// The set trap of `proxy_set_mode` with its operands held as roots `[target, handler, receiver,
    /// key, value]`: the trap is called on the handler, or the set goes to the target when the trap
    /// is absent.
    fn proxy_set_rooted(
        &mut self,
        p: &ResidualProgram,
        roots: [crate::heap::RootId; 5],
        property: PropertyKey,
        strict: bool,
    ) -> Result<bool, JsError> {
        let [target, handler, receiver, key, value] = roots;
        let trap = self.proxy_trap(
            p,
            self.core.heap.root_value(handler).unwrap(),
            self.trap_atom(ProxyTrap::Set),
        )?;
        if trap.is_null() || trap.is_undefined() {
            let (delegate_target, receiver, value) = (
                self.core.heap.root_value(target).unwrap(),
                self.core.heap.root_value(receiver).unwrap(),
                self.core.heap.root_value(value).unwrap(),
            );
            return self.proxy_set_target(p, delegate_target, receiver, property, value, strict);
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy set trap is not callable".into()));
        }
        let result = self.call_proxy_set_trap(p, trap, roots)?;
        let (target, key, value) = (
            self.core.heap.root_value(target).unwrap(),
            self.core.heap.root_value(key).unwrap(),
            self.core.heap.root_value(value).unwrap(),
        );
        let accepted = self.truthy(result);
        self.validate_proxy_store(p, target, key, value, strict, result)?;
        Ok(accepted)
    }

    /// Calls the set `trap` on the handler of the rooted `roots` with its target, key, value and
    /// receiver, in that order.
    fn call_proxy_set_trap(
        &mut self,
        p: &ResidualProgram,
        trap: Value,
        roots: [crate::heap::RootId; 5],
    ) -> Result<Value, JsError> {
        let [target, handler, receiver, key, value] = roots;
        self.call_value(
            p,
            trap,
            self.core.heap.root_value(handler).unwrap(),
            &[
                self.core.heap.root_value(target).unwrap(),
                self.core.heap.root_value(key).unwrap(),
                self.core.heap.root_value(value).unwrap(),
                self.core.heap.root_value(receiver).unwrap(),
            ],
        )
    }
}
