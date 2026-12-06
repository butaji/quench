use super::object_descriptors::{PropertyDescriptorRecord, TypedArrayIndexKey};
use super::property_key::PropertyKey;
use super::*;

/// The positions of `Object.defineProperty`'s target, key and descriptor arguments.
const DEFINE_PROPERTY_ARGUMENTS: [usize; 3] = [0, 1, 2];

#[derive(Clone, Copy)]
pub enum PropertyDefinitionKind {
    Object,
    Reflect,
}

pub(super) struct RootedPropertyDescriptor {
    value: Option<RootId>,
    getter: Option<RootId>,
    setter: Option<RootId>,
    writable: Option<bool>,
    enumerable: Option<bool>,
    configurable: Option<bool>,
}

impl RootedPropertyDescriptor {
    pub(super) fn new(heap: &mut Heap, record: PropertyDescriptorRecord) -> Self {
        Self {
            value: record.value.map(|v| heap.root(v)),
            getter: record.getter.map(|v| heap.root(v)),
            setter: record.setter.map(|v| heap.root(v)),
            writable: record.writable,
            enumerable: record.enumerable,
            configurable: record.configurable,
        }
    }
    pub(super) fn resolve(&self, heap: &Heap) -> PropertyDescriptorRecord {
        PropertyDescriptorRecord {
            value: self.value.map(|r| heap.root_value(r).unwrap()),
            getter: self.getter.map(|r| heap.root_value(r).unwrap()),
            setter: self.setter.map(|r| heap.root_value(r).unwrap()),
            writable: self.writable,
            enumerable: self.enumerable,
            configurable: self.configurable,
        }
    }
    pub(super) fn release(self, heap: &mut Heap) {
        for root in [self.value, self.getter, self.setter].into_iter().flatten() {
            heap.release_root(root);
        }
    }
}

impl Vm {
    pub(super) fn define_property_from_descriptor(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        kind: PropertyDefinitionKind,
    ) -> Result<Value, JsError> {
        let [target, key, descriptor] = DEFINE_PROPERTY_ARGUMENTS
            .map(|index| args.get(index).copied().unwrap_or(Value::UNDEFINED));
        // The heap does not move values: the call roots keep the arguments, and the key once
        // converted, across the conversions' guest code.
        let start = self.call_stack.active_call_roots.len();
        self.call_stack
            .active_call_roots
            .extend([target, key, descriptor]);
        let outcome = (|| {
            if !self.is_object_like(target) {
                return Err(self.type_error(p, "defineProperty target is not an object".into()));
            }
            let key = self.to_property_key(p, key)?;
            self.call_stack.active_call_roots.push(key);
            let record = self.to_property_descriptor(p, descriptor)?;
            match kind {
                PropertyDefinitionKind::Reflect => {
                    let accepted = self.define_own_property_record(p, target, key, record)?;
                    Ok(Self::integrity_bool(accepted))
                }
                PropertyDefinitionKind::Object => {
                    self.define_property_or_throw(p, target, key, record)?;
                    Ok(target)
                }
            }
        })();
        self.call_stack.active_call_roots.truncate(start);
        outcome
    }

    pub fn define_property_or_throw(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<(), JsError> {
        if self.define_own_property_record(p, target, key, descriptor)? {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot define property".into()))
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn define_own_property_record(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        record: PropertyDescriptorRecord,
    ) -> Result<bool, JsError> {
        let _stack = self.enter_stack()?;
        if self.is_wasm_gc_object(target) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        if matches!(self.core.heap.get(target), Some(Cell::Proxy { .. })) {
            if self.is_host_private_symbol(key) {
                return Ok(false);
            }
            // A trap runs guest code, and the definition is read back through these roots.
            let target = self.core.heap.root(target);
            let key = self.core.heap.root(key);
            let descriptor = RootedPropertyDescriptor::new(&mut self.core.heap, record);
            let outcome = self.define_proxy_property_record(p, target, key, &descriptor);
            descriptor.release(&mut self.core.heap);
            self.core.heap.release_root(key);
            self.core.heap.release_root(target);
            return outcome;
        }
        // The heap does not move values, so the call roots keep each of them, unchanged,
        // across whatever guest code a deferred namespace or a lazy member runs.
        let start = self.call_stack.active_call_roots.len();
        self.call_stack.active_call_roots.extend(
            [target, key]
                .into_iter()
                .chain(record.value)
                .chain(record.getter)
                .chain(record.setter),
        );
        let outcome = self.define_ordinary_own_property(p, target, key, record);
        self.call_stack.active_call_roots.truncate(start);
        outcome
    }

    /// DefineOwnProperty of an index an exotic object answers outside its shape: a typed
    /// array's element, or a String wrapper's unit, which is non-configurable and read-only,
    /// so a definition only validates against it (ValidateAndApplyPropertyDescriptor changes
    /// nothing). `None` for any other object or key.
    fn define_exotic_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<Option<bool>, JsError> {
        if matches!(self.core.heap.get(object), Some(Cell::TypedArray { .. })) {
            match Self::typed_array_index_key(self.atom_name(atom)) {
                TypedArrayIndexKey::Index(index) => {
                    return self
                        .define_typed_array_property(p, object, index, descriptor)
                        .map(Some);
                }
                TypedArrayIndexKey::Invalid => return Ok(Some(false)),
                TypedArrayIndexKey::NotCanonical => {}
            }
        }
        let Some(unit) = self.string_wrapper_unit(object, PropertyKey::string(atom)) else {
            return Ok(None);
        };
        let current = PropertyDescriptorRecord::from_attributes(
            unit,
            super::string_wrapper::STRING_INDEX_ATTRIBUTES,
        );
        Ok(Some(descriptor.compatible_with(
            Some(current),
            true,
            |a, b| self.same_value(a, b),
        )))
    }

    /// `define_own_property_record` of a target that is no proxy, its values kept by the
    /// caller's call roots.
    fn define_ordinary_own_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<bool, JsError> {
        let property = match self.string_key_atom(key) {
            Some(atom) => PropertyKey::string(atom),
            None if self.core.heap.is_symbol(key) => PropertyKey::symbol(key),
            _ => unreachable!("DefineOwnProperty receives a property key"),
        };
        if let PropertyKey::String(atom) = property {
            if let Some(defined) = self.define_exotic_index(p, object, atom, descriptor)? {
                return Ok(defined);
            }
            if let Some(defined) =
                self.define_string_key_answer(p, object, property, atom, descriptor)?
            {
                return Ok(defined);
            }
        }
        self.materialize_watched_member(p, object, property, descriptor)?;
        self.define_ordinary_property_key(object, property, descriptor)
    }

    /// The answer of a string key that the array's length, an array index or a module
    /// namespace answers itself; `None` leaves the key to the ordinary definition.
    fn define_string_key_answer(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        property: PropertyKey,
        atom: Atom,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<Option<bool>, JsError> {
        if self.core.heap.array(object).is_some()
            && atom == self.atom_state.length_atom
            && !self
                .object_data(object)
                .is_some_and(Object::is_arguments_object)
        {
            return self.define_array_length(p, object, descriptor).map(Some);
        }
        self.settle_string_key_lazy_state(p, object, property, descriptor)?;
        if self.core.heap.array(object).is_some()
            && let Some(index) = super::object_static::array_index(self.atom_name(atom))
        {
            return self
                .define_array_property(object, index as usize, descriptor)
                .map(Some);
        }
        if self
            .object_data(object)
            .is_some_and(Object::is_module_namespace)
        {
            return self
                .define_namespace_property(p, object, atom, descriptor)
                .map(Some);
        }
        Ok(None)
    }

    /// The deferred namespace and the lazy data property a string key's definition settles
    /// first.
    fn settle_string_key_lazy_state(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        property: PropertyKey,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<(), JsError> {
        self.evaluate_deferred_namespace_for_key(p, object, Some(property))?;
        // A lazy data property is configurable with the attributes its data property
        // will have, so only a descriptor that keeps more of it needs its value.
        if !descriptor.replaces_kind_fields() {
            self.materialize_lazy_data_property(p, object, property)?;
        }
        Ok(())
    }

    /// `[[DefineOwnProperty]]` of a module namespace's binding `atom`: the descriptor may only
    /// restate the binding's current value.
    fn define_namespace_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<bool, JsError> {
        let Some(current) = self.module_namespace_value(p, object, atom)? else {
            return Ok(false);
        };
        Ok(descriptor.configurable != Some(true)
            && descriptor.enumerable != Some(false)
            && descriptor.writable != Some(false)
            && !descriptor.has_accessor_fields()
            && descriptor.value.is_none_or(|v| self.same_value(current, v)))
    }

    /// A watched member (one a binding stands for, or one its initializer redefines)
    /// materializes before any definition, as before a write.
    fn materialize_watched_member(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        property: PropertyKey,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<(), JsError> {
        if self.watched_lazy_member(object, property)
            || (matches!(property, PropertyKey::Symbol(_)) && !descriptor.replaces_kind_fields())
        {
            self.materialize_lazy_data_property(p, object, property)?;
        }
        Ok(())
    }

    fn define_proxy_property_record(
        &mut self,
        p: &ResidualProgram,
        proxy: RootId,
        key: RootId,
        record: &RootedPropertyDescriptor,
    ) -> Result<bool, JsError> {
        let proxy = self.core.heap.root_value(proxy).unwrap();
        let Some((target, handler)) = self.proxy_parts(proxy) else {
            unreachable!("proxy definition dispatch")
        };
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let target = self.core.heap.root(target);
        let handler = self.core.heap.root(handler);
        let outcome = self.call_proxy_define_trap(p, target, handler, key, record);
        self.core.heap.release_root(target);
        self.core.heap.release_root(handler);
        outcome
    }

    /// `[[DefineOwnProperty]]` of a proxy's `target` through its handler's `defineProperty`
    /// trap; without one, the definition goes to the target.
    fn call_proxy_define_trap(
        &mut self,
        p: &ResidualProgram,
        target: RootId,
        handler: RootId,
        key: RootId,
        record: &RootedPropertyDescriptor,
    ) -> Result<bool, JsError> {
        let atom = self.trap_atom(ProxyTrap::DefineProperty);
        let object = self.core.heap.root_value(handler).unwrap();
        let trap = self.get_property(p, object, atom)?;
        if trap.is_undefined() || trap.is_null() {
            let object = self.core.heap.root_value(target).unwrap();
            let property = self.core.heap.root_value(key).unwrap();
            return self.define_own_property_record(
                p,
                object,
                property,
                record.resolve(&self.core.heap),
            );
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy defineProperty trap is not callable".into()));
        }
        let trap = self.core.heap.root(trap);
        let result = self.run_define_trap(p, trap, handler, target, key, record);
        self.core.heap.release_root(trap);
        result
    }

    /// The `defineProperty` trap call, with the descriptor object it receives rooted for the call.
    fn run_define_trap(
        &mut self,
        p: &ResidualProgram,
        trap: RootId,
        handler: RootId,
        target: RootId,
        key: RootId,
        record: &RootedPropertyDescriptor,
    ) -> Result<bool, JsError> {
        let descriptor = self.from_property_descriptor(record.resolve(&self.core.heap))?;
        let descriptor = self.core.heap.root(descriptor);
        let outcome = (|| {
            let callee = self.core.heap.root_value(trap).unwrap();
            let receiver = self.core.heap.root_value(handler).unwrap();
            let object = self.core.heap.root_value(target).unwrap();
            let property = self.core.heap.root_value(key).unwrap();
            let view = self.core.heap.root_value(descriptor).unwrap();
            let result = self.call_value(p, callee, receiver, &[object, property, view])?;
            if !self.truthy(result) {
                return Ok(false);
            }
            self.validate_proxy_define_property_record(p, target, key, record)?;
            Ok(true)
        })();
        self.core.heap.release_root(descriptor);
        outcome
    }
}
