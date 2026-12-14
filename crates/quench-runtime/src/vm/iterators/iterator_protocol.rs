//! iterator protocol: iterator protocol.

use super::*;
use crate::api::DescriptorFields;

impl Vm {
    /// Whether neither `iterator` nor any prototype in its chain has `key`, which the shapes
    /// alone decide: a built-in iterator record, or an ordinary object, with no own `key` (in
    /// its shape or side table) above a chain of ordinary objects (`Vm::plain_property_lookup`).
    /// `false` when they cannot, as for a Proxy, whose `get` trap observes the lookup.
    pub(in crate::vm) fn iterator_lacks_property(&self, iterator: Value, key: PropertyKey) -> bool {
        let Some(record) = self.heap.iterator(iterator) else {
            return self.plain_property_lookup(iterator, key) == Some(None);
        };
        let data = &record.object;
        if self.property_shape_slot(data.shape(), key).is_some()
            || (data.has_side_descriptors(self.heap.extras_arena()) && self.descriptors.contains_key(&(iterator, key)))
        {
            return false;
        }
        let proto = data.proto();
        proto.is_null()
            || self.iterator_absence_proved(proto, key)
            || self.plain_property_lookup(proto, key) == Some(None)
    }

    pub fn iterator_step_value(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Option<Value>, JsError> {
        self.with_call_roots([iterator], |vm| {
            let step = vm.iterator_next(p, iterator)?;
            vm.iterator_result_value(p, step)
        })
    }

    /// The iterator whose `return` a close of `iterator` reads: a Protocol or AsyncFromSync
    /// record closes its source, so the walk ends at the first other record (or non-record).
    pub(in crate::vm) fn iterator_close_target(&self, iterator: Value) -> Value {
        let mut current = iterator;
        while let Some(IteratorRecord {
            source,
            kind: IteratorKind::Protocol | IteratorKind::AsyncFromSync,
            ..
        }) = self.heap.iterator(current)
        {
            current = *source;
        }
        current
    }

    /// `iterator_close` of an iterator whose `return` is absent along its chain, which ends
    /// the close with `undefined` before any call (the shapes decide it, as in
    /// `iterator_close`); `None` for any other, which may call guest code or throw.
    pub fn iterator_close_in_place(&self, iterator: Value) -> Option<Value> {
        let current = self.iterator_close_target(iterator);
        let key = PropertyKey::string(self.atom.runtime.iterator_return);
        self.iterator_lacks_property(current, key)
            .then_some(Value::UNDEFINED)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn iterator_close(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        self.with_call_roots([iterator], |vm| {
            let target = vm.iterator_close_target(iterator);
            if target != iterator {
                return vm.iterator_close(p, target);
            }
            let atom = vm.atom.runtime.iterator_return;
            // GetMethod of an absent `return` yields undefined and the close ends (ECMA-262
            // 7.4.11 steps 3-5); the shapes of a built-in iterator's chain decide that without
            // the general lookup.
            if vm.iterator_lacks_property_proving(iterator, PropertyKey::string(atom)) {
                return Ok(Value::UNDEFINED);
            }
            let method = vm.get_property(p, iterator, atom)?;
            if method.is_undefined() || method.is_null() {
                return Ok(Value::UNDEFINED);
            }
            if !vm.is_function(method) {
                return Err(vm.type_error(p, "iterator return method is not callable".into()));
            }
            let result = vm.call_value(p, method, iterator, &[])?;
            if !vm.is_object_like(result) {
                return Err(vm.type_error(p, "iterator return result is not an object".into()));
            }
            Ok(result)
        })
    }

    pub(in crate::vm) fn iterator_protocol_return(
        &mut self,
        p: &ResidualProgram,
        wrapper: Value,
    ) -> Result<Value, JsError> {
        let source = match self.heap.iterator(wrapper) {
            Some(IteratorRecord {
                source,
                kind: IteratorKind::Protocol,
                ..
            }) => *source,
            _ => return Err(self.type_error(p, "iterator wrapper receiver is invalid".into())),
        };
        let atom = self.atom.runtime.iterator_return;
        let method = self.get_property(p, source, atom)?;
        if method.is_null() || method.is_undefined() {
            return self.iterator_result(Value::UNDEFINED, true);
        }
        if !self.is_function(method) {
            return Err(self.type_error(p, "iterator return method is not callable".into()));
        }
        let result = self.call_value(p, method, source, &[])?;
        if !self.is_object_like(result) {
            return Err(self.type_error(p, "iterator return result is not an object".into()));
        }
        Ok(result)
    }

    pub(super) fn iterator_native(&mut self, native: Native, realm: Option<Value>) -> Value {
        realm
            .map(|realm| self.native_with_realm(native, realm, realm))
            .unwrap_or_else(|| self.native_value(native))
    }

    pub fn get_iterator(&mut self, p: &ResidualProgram, source: Value) -> Result<Value, JsError> {
        // The intrinsic method's iterator, made without looking it up or calling it.
        if self.array_iteration_intact(source) {
            return self.array_iterator_native(p, Native::ArrayValues, source);
        }
        self.with_call_roots([source], |vm| {
            if let Some(symbol) = vm.well_known_symbols.get(WellKnownSymbol::Iterator) {
                return vm.iterator_from_symbol_method(p, source, symbol);
            }
            vm.iterator_for_builtin(p, source)
        })
    }

    /// The iterator `source`'s `[Symbol.iterator]` method (`symbol`) returns.
    fn iterator_from_symbol_method(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        symbol: Value,
    ) -> Result<Value, JsError> {
        let method = self.get_index(p, source, symbol)?;
        if method.is_undefined() || method.is_null() {
            return Err(self.type_error(p, "value is not iterable".into()));
        }
        if !self.is_function(method) {
            return Err(self.type_error(p, "iterator method is not callable".into()));
        }
        let iterator = self.call_value(p, method, source, &[])?;
        if !self.is_object_like(iterator) {
            return Err(self.type_error(p, "iterator method did not return an object".into()));
        }
        Ok(iterator)
    }

    /// The built-in iterator of a value without a `[Symbol.iterator]` method: an array, typed
    /// array, string, Map or Set.
    fn iterator_for_builtin(
        &mut self,
        p: &ResidualProgram,
        source: Value,
    ) -> Result<Value, JsError> {
        let kind = if self.heap.array(source).is_some()
            || matches!(self.heap.get(source), Some(Cell::TypedArray { .. }))
        {
            IteratorKind::Array
        } else if self.heap.is_string(source) {
            IteratorKind::String
        } else if self.heap.is_map(source) {
            IteratorKind::MapEntries
        } else if self.heap.is_set(source) {
            IteratorKind::SetValues
        } else {
            return Err(self.type_error(p, "value is not iterable".into()));
        };
        Ok(self.heap.alloc_iterator(IteratorRecord {
            object: Self::empty_object(self.proto.iterator),
            source,
            kind,
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt::default(),
        }))
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn iterator_from(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let iterator =
            self.iterator_flattenable_source(p, value, IteratorPrimitiveHandling::IterateStrings)?;
        let next_atom = self.atom.runtime.next;
        let next_method = self.get_property(p, iterator, next_atom)?;
        self.with_call_roots([iterator, next_method], |vm| {
            let constructor_atom = vm.intern_atom("Iterator");
            let constructor = vm.get_property(p, vm.realm.globals, constructor_atom)?;
            let prototype_atom = vm.prototype_atom();
            let iterator_prototype = vm.get_property(p, constructor, prototype_atom)?;
            let mut current = vm.object_get_prototype_of(p, iterator)?;
            while !current.is_null() {
                if vm.same_value(current, iterator_prototype) {
                    return Ok(iterator);
                }
                current = vm.object_get_prototype_of(p, current)?;
            }
            vm.protocol_iterator(iterator, next_method)
        })
    }

    pub(super) fn iterator_flattenable_source(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        primitives: IteratorPrimitiveHandling,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(value)
            && !(matches!(primitives, IteratorPrimitiveHandling::IterateStrings)
                && self.heap.is_string(value))
        {
            return Err(self.type_error(
                p,
                "iterator input must be an object or an allowed string".into(),
            ));
        }
        self.with_call_roots([value], |vm| {
            let Some(symbol) = vm.well_known_symbols.get(WellKnownSymbol::Iterator) else {
                return vm.get_iterator(p, value);
            };
            let method = vm.get_index(p, value, symbol)?;
            let iterator = if method.is_null() || method.is_undefined() {
                value
            } else {
                if !vm.is_function(method) {
                    return Err(vm.type_error(p, "iterator method is not callable".into()));
                }
                vm.call_value(p, method, value, &[])?
            };
            if !vm.is_object_like(iterator) {
                return Err(vm.type_error(p, "iterator method did not return an object".into()));
            }
            Ok(iterator)
        })
    }

    pub(super) fn protocol_iterator(
        &mut self,
        source: Value,
        next_method: Value,
    ) -> Result<Value, JsError> {
        let prototypes = self
            .realm
            .intrinsics
            .iterator_prototypes
            .get(&self.realm.globals)
            .copied();
        let prototype = prototypes
            .map(|prototypes| prototypes.wrapper)
            .unwrap_or(self.proto.wrap_for_valid_iterator);
        Ok(self.with_call_roots([source, next_method], |vm| {
            vm.heap.alloc_iterator(IteratorRecord {
                object: Self::empty_object(prototype),
                source,
                kind: IteratorKind::Protocol,
                index: 0,
                done: false,
                ext: crate::heap::IteratorExt {
                    next_method: Some(next_method),
                    ..Default::default()
                },
            })
        }))
    }

    pub(in crate::vm) fn iterator_prototype_getter(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let iterator_atom = self.intern_atom("Iterator");
        self.get_property(p, self.realm.globals, iterator_atom)
    }

    pub(in crate::vm) fn iterator_prototype_setter(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        name: &str,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_object_like(receiver) {
            return Err(self.type_error(p, "Iterator prototype setter requires an object".into()));
        }
        if receiver == self.proto.iterator {
            return Err(self.type_error(p, "Cannot assign to Iterator.prototype intrinsic".into()));
        }
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.with_call_roots([receiver, value], |vm| {
            let key = if name == "constructor" {
                vm.heap.alloc_string(JsString::from_text(name))
            } else {
                vm.well_known_symbols
                    .get(WellKnownSymbol::ToStringTag)
                    .unwrap()
            };
            vm.define_property_or_throw(p, receiver, key, DescriptorFields::<Value>::data(value))
        })?;
        Ok(Value::UNDEFINED)
    }
}
