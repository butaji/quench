//! Vm object get: property writes.

use super::*;
use crate::staged::{Sloppy, Strict, Strictness};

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
        self.proxy_set_mode::<Sloppy>(p, target, handler, receiver, property, value)
    }

    /// `proxy_set_mode` of the store's strictness `strict`, which the store's code fixes: the one edge that
    /// names the `Strictness` marker the set runs under.
    pub(in crate::vm) fn proxy_set_as(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        handler: Value,
        receiver: Value,
        property: PropertyKey,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        if strict {
            self.proxy_set_mode::<Strict>(p, target, handler, receiver, property, value)
        } else {
            self.proxy_set_mode::<Sloppy>(p, target, handler, receiver, property, value)
        }
    }

    pub(in crate::vm) fn proxy_set_mode<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        handler: Value,
        receiver: Value,
        property: PropertyKey,
        value: Value,
    ) -> Result<bool, JsError> {
        if self.handler_lacks_trap(handler, ProxyTrap::Set)
            && !matches!(property, PropertyKey::Private(..))
        {
            return self.proxy_set_target::<S>(p, target, receiver, property, value);
        }
        let key = self.proxy_key_value(p, property)?;
        self.require_live_proxy(p, handler)?;
        let target = self.heap.root(target);
        let handler = self.heap.root(handler);
        let receiver = self.heap.root(receiver);
        let key = self.heap.root(key);
        let value = self.heap.root(value);
        let roots = [target, handler, receiver, key, value];
        let outcome = self.proxy_set_rooted::<S>(p, roots, property);
        for root in roots {
            self.heap.release_root(root);
        }
        outcome
    }

    /// The set trap of `proxy_set_mode` with its operands held as roots `[target, handler, receiver,
    /// key, value]`: the trap is called on the handler, or the set goes to the target when the trap
    /// is absent.
    fn proxy_set_rooted<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        roots: [crate::heap::RootId; 5],
        property: PropertyKey,
    ) -> Result<bool, JsError> {
        let [target, handler, receiver, key, value] = roots;
        let trap = self.proxy_trap(
            p,
            self.heap.root_value(handler).unwrap(),
            self.trap_atom(ProxyTrap::Set),
        )?;
        if trap.is_null() || trap.is_undefined() {
            let (delegate_target, receiver, value) = (
                self.heap.root_value(target).unwrap(),
                self.heap.root_value(receiver).unwrap(),
                self.heap.root_value(value).unwrap(),
            );
            return self.proxy_set_target::<S>(p, delegate_target, receiver, property, value);
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy set trap is not callable".into()));
        }
        let result = self.call_proxy_set_trap(p, trap, roots)?;
        let (target, key, value) = (
            self.heap.root_value(target).unwrap(),
            self.heap.root_value(key).unwrap(),
            self.heap.root_value(value).unwrap(),
        );
        let accepted = self.truthy(result);
        self.validate_proxy_store::<S>(p, target, key, value, result)?;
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
            self.heap.root_value(handler).unwrap(),
            &[
                self.heap.root_value(target).unwrap(),
                self.heap.root_value(key).unwrap(),
                self.heap.root_value(value).unwrap(),
                self.heap.root_value(receiver).unwrap(),
            ],
        )
    }
}
