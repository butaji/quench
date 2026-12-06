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
        let proxy = self.core.heap.root(proxy);
        let target = self.core.heap.root(target);
        let handler = self.core.heap.root(handler);
        let key = self.core.heap.root(key);
        let mut result_root = None;
        let mut target_descriptor_root = None;
        let outcome = self.proxy_descriptor_rooted(
            p,
            target,
            handler,
            key,
            &mut result_root,
            &mut target_descriptor_root,
        );
        self.release_proxy_roots([
            Some(proxy),
            Some(target),
            Some(handler),
            Some(key),
            result_root,
            target_descriptor_root,
        ]);
        outcome
    }

    fn release_proxy_roots(&mut self, roots: [Option<crate::heap::RootId>; 6]) {
        for root in roots.into_iter().flatten() {
            self.core.heap.release_root(root);
        }
    }

    /// `proxy_own_property_descriptor` with the target, handler and key rooted: the trap is called
    /// (or the target asked when it is absent), and the answer is checked against the target. The
    /// roots taken for the trap's result and the target's descriptor are left in `result_root` and
    /// `target_descriptor_root` for the caller to release.
    fn proxy_descriptor_rooted(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        handler: crate::heap::RootId,
        key: crate::heap::RootId,
        result_root: &mut Option<crate::heap::RootId>,
        target_descriptor_root: &mut Option<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        let atom = self.trap_atom(ProxyTrap::GetOwnPropertyDescriptor);
        let trap = self.get_property(p, self.core.heap.root_value(handler).unwrap(), atom)?;
        if trap.is_null() || trap.is_undefined() {
            return self.object_get_own_property_descriptor(
                p,
                &[
                    self.core.heap.root_value(target).unwrap(),
                    self.core.heap.root_value(key).unwrap(),
                ],
            );
        }
        let result = self.descriptor_trap_answer(p, trap, target, handler, key)?;
        let result = self.core.heap.root(result);
        *result_root = Some(result);
        let current = self.root_target_descriptor(p, target, key)?;
        *target_descriptor_root = Some(current);
        if self.core.heap.root_value(result).unwrap().is_undefined() {
            return self.hidden_target_descriptor(p, target, current);
        }
        self.checked_trap_descriptor(p, target, result, current)
    }

    /// The answer of the getOwnPropertyDescriptor `trap` of the proxy's `handler`, called with the
    /// target and `key`: a callable trap whose answer is an object or `undefined`.
    fn descriptor_trap_answer(
        &mut self,
        p: &ResidualProgram,
        trap: Value,
        target: crate::heap::RootId,
        handler: crate::heap::RootId,
        key: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        if !self.is_function(trap) {
            return Err(self.type_error(
                p,
                "proxy getOwnPropertyDescriptor trap is not callable".into(),
            ));
        }
        let result = self.call_value(
            p,
            trap,
            self.core.heap.root_value(handler).unwrap(),
            &[
                self.core.heap.root_value(target).unwrap(),
                self.core.heap.root_value(key).unwrap(),
            ],
        )?;
        if !result.is_undefined() && !self.is_object_like(result) {
            return Err(self.type_error(
                p,
                "proxy getOwnPropertyDescriptor trap must return an object or undefined".into(),
            ));
        }
        Ok(result)
    }

    /// The target's own descriptor of `key`, rooted.
    fn root_target_descriptor(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        key: crate::heap::RootId,
    ) -> Result<crate::heap::RootId, JsError> {
        let current = self.object_get_own_property_descriptor(
            p,
            &[
                self.core.heap.root_value(target).unwrap(),
                self.core.heap.root_value(key).unwrap(),
            ],
        )?;
        Ok(self.core.heap.root(current))
    }

    /// The answer of a trap that reports no descriptor (`undefined`) for a property of the target
    /// whose `current` descriptor is rooted: it may hide only a configurable property of an
    /// extensible target.
    fn hidden_target_descriptor(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        current: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        let current = self.core.heap.root_value(current).unwrap();
        if current.is_undefined() {
            return Ok(Value::UNDEFINED);
        }
        if !self.descriptor_flag(current, self.atom_state.runtime_atoms.configurable) {
            return Err(self.type_error(
                p,
                "proxy getOwnPropertyDescriptor trap cannot hide a target property".into(),
            ));
        }
        let extensible =
            self.object_is_extensible(p, &[self.core.heap.root_value(target).unwrap()])?;
        if !self.truthy(extensible) {
            return Err(self.type_error(
                p,
                "proxy getOwnPropertyDescriptor trap cannot hide a target property".into(),
            ));
        }
        Ok(Value::UNDEFINED)
    }

    /// The descriptor a trap reports (rooted `result`) for a property whose target descriptor
    /// (rooted `current`) is held: it is completed and must be compatible with the target.
    fn checked_trap_descriptor(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        result: crate::heap::RootId,
        current: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        let extensible =
            self.object_is_extensible(p, &[self.core.heap.root_value(target).unwrap()])?;
        let extensible = self.truthy(extensible);
        let record = self.to_property_descriptor(p, self.core.heap.root_value(result).unwrap())?;
        let normalized = self.complete_property_descriptor(record)?;
        let record = self.own_descriptor_record(normalized);
        let current = self.core.heap.root_value(current).unwrap();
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
                "proxy getOwnPropertyDescriptor trap returned an incompatible descriptor".into(),
            ));
        }
        Ok(normalized)
    }
}
