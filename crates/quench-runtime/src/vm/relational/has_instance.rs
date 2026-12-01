//! `instanceof` against a constructor's `Symbol.hasInstance`: the holder cache, the native `@@hasInstance` check, and the ordinary `OrdinaryHasInstance` walk.

use super::*;

impl Vm {
    /// The slot of `constructor`'s own data `prototype` when it has no own `@@hasInstance`.
    pub(super) fn instanceof_constructor_slot(&mut self, constructor: Value) -> Option<usize> {
        let has_instance =
            PropertyKey::symbol(self.well_known_symbols.get(WellKnownSymbol::HasInstance)?);
        if self
            .property_attributes(constructor, has_instance)
            .is_some()
        {
            return None;
        }
        let prototype = PropertyKey::string(self.prototype_atom());
        if self.property_attributes(constructor, prototype)?.accessor {
            return None;
        }
        Some(self.object_property_slot(constructor, prototype)?.1)
    }

    /// Whether `holder`'s `@@hasInstance` is the native `Function.prototype[@@hasInstance]`
    /// as a data property; remembers a holder whose property can never change.
    /// Whether the `@@hasInstance` a constructor with prototype `holder` inherits is the
    /// native one held as data (`verify_has_instance_holder`): the first object on the chain
    /// with an own `@@hasInstance` holds it, and no proxy precedes it. A subclass constructor
    /// inherits it through its parent constructors.
    pub(super) fn inherits_native_has_instance(&mut self, holder: Value) -> bool {
        if self.remembers_inheriting_holder(holder) {
            return true;
        }
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::HasInstance) else {
            return false;
        };
        let mut current = holder;
        loop {
            if current == self.instanceof_has_instance_holder {
                self.remember_inheriting_holder(holder);
                return true;
            }
            if matches!(self.heap.get(current), Some(Cell::Proxy { .. })) {
                return false;
            }
            if self
                .property_attributes(current, PropertyKey::symbol(symbol))
                .is_some()
            {
                return self.verify_has_instance_holder(current);
            }
            let Some(object) = self.heap.object(current) else {
                return false;
            };
            current = object.proto();
            if current.is_null() {
                return false;
            }
        }
    }

    /// Records that `holder` inherits the remembered native `@@hasInstance` holder, under the
    /// cell of the links up to it, each marked a prototype first, so a change to any retires
    /// the record (`Vm::chain_cell`). The native holder's own `@@hasInstance` is read-only and
    /// non-configurable, so it is no link of the cell.
    pub(super) fn remember_inheriting_holder(&mut self, holder: Value) {
        let mut current = holder;
        let mut depth = 0u8;
        while current != self.instanceof_has_instance_holder {
            let Some(object) = self.heap.object(current) else {
                return;
            };
            current = object.proto();
            let Some(deeper) = depth.checked_add(1) else {
                return;
            };
            depth = deeper;
        }
        if let Some(cell) = self.chain_cell(holder, depth) {
            self.instanceof_inheriting_holders[instanceof_holder_index(holder)] =
                Some((holder, cell));
        }
    }

    pub(super) fn verify_has_instance_holder(&mut self, holder: Value) -> bool {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::HasInstance) else {
            return false;
        };
        let Some(attributes) = self.property_attributes(holder, PropertyKey::symbol(symbol)) else {
            return false;
        };
        let native = !attributes.accessor
            && self.symbol_property(holder, symbol).is_some_and(|method| {
                matches!(
                    self.heap.function(method),
                    Some(FunctionRecord {
                        kind: FunctionKind::Native(Native::FunctionPrototypeHasInstance),
                        ..
                    })
                )
            });
        if native && !attributes.writable && !attributes.configurable {
            self.set_instanceof_has_instance_holder(holder);
        }
        native
    }

    pub(in crate::vm) fn set_instanceof_has_instance_holder(&mut self, holder: Value) {
        self.instanceof_has_instance_holder = holder;
        self.instanceof_has_instance_link = ProtoLink::of(holder);
    }

    pub fn ordinary_has_instance(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
    ) -> Result<bool, JsError> {
        let _stack = self.enter_stack()?;
        self.with_call_roots([constructor, value], |vm| {
            if !vm.is_function(constructor) {
                return Ok(false);
            }
            let bound_env = match vm.heap.function(constructor) {
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::FunctionBoundCall),
                    env,
                    ..
                }) => Some(*env),
                _ => None,
            };
            if let Some(env) = bound_env {
                let target_atom = vm.runtime_atoms.bound_target;
                let target = vm
                    .own_property(env, target_atom)
                    .unwrap_or(Value::UNDEFINED);
                return vm.instanceof(p, value, target);
            }
            if !vm.is_object_like(value) {
                return Ok(false);
            }
            let prototype_atom = vm.prototype_atom();
            let prototype = vm.get_property(p, constructor, prototype_atom)?;
            if !vm.is_object_like(prototype) {
                return Err(vm.type_error(p, "instanceof prototype is not an object".into()));
            }
            vm.with_call_roots([prototype], |vm| {
                let current_root = vm.heap.root(value);
                let result = (|| {
                    loop {
                        let current = vm
                            .root_value(current_root)
                            .expect("rooted instanceof traversal object");
                        let next = vm.object_get_prototype_of(p, current)?;
                        vm.heap.update_root(current_root, next);
                        if next.is_null() {
                            return Ok(false);
                        }
                        if next == prototype {
                            return Ok(true);
                        }
                    }
                })();
                vm.heap.release_root(current_root);
                result
            })
        })
    }
}
