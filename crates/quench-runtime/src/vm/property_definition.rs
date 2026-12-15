use super::object_descriptors::TypedArrayIndexKey;
use super::property_key::PropertyKey;
use super::*;
use crate::api::DescriptorFields;

/// The positions of `Object.defineProperty`'s target, key and descriptor arguments.
const DEFINE_PROPERTY_ARGUMENTS: [usize; 3] = [0, 1, 2];

#[derive(Clone, Copy)]
pub enum PropertyDefinitionKind {
    Object,
    Reflect,
}

/// A property descriptor whose object fields are GC roots: the `DescriptorFields<Value>` shape
/// over `RootId`s, so a definition keeps its values alive while guest code runs.
impl DescriptorFields<RootId> {
    pub(super) fn new(heap: &mut Heap, record: DescriptorFields<Value>) -> Self {
        Self {
            value: record.value.map(|v| heap.root(v)),
            get: record.get.map(|v| heap.root(v)),
            set: record.set.map(|v| heap.root(v)),
            writable: record.writable,
            enumerable: record.enumerable,
            configurable: record.configurable,
        }
    }
    pub(super) fn resolve(&self, heap: &Heap) -> DescriptorFields<Value> {
        DescriptorFields::<Value> {
            value: self.value.map(|r| heap.root_value(r).unwrap()),
            get: self.get.map(|r| heap.root_value(r).unwrap()),
            set: self.set.map(|r| heap.root_value(r).unwrap()),
            writable: self.writable,
            enumerable: self.enumerable,
            configurable: self.configurable,
        }
    }
    pub(super) fn release(self, heap: &mut Heap) {
        for root in [self.value, self.get, self.set].into_iter().flatten() {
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
        let start = self.active.call_roots.len();
        self.active.call_roots.extend([target, key, descriptor]);
        let outcome = (|| {
            if !self.is_object_like(target) {
                return Err(self.type_error(p, "defineProperty target is not an object".into()));
            }
            let key = self.to_property_key(p, key)?;
            self.active.call_roots.push(key);
            let record = self.property_descriptor_fields(p, descriptor)?;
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
        self.active.call_roots.truncate(start);
        outcome
    }

    pub fn define_property_or_throw(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        descriptor: DescriptorFields<Value>,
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
        record: DescriptorFields<Value>,
    ) -> Result<bool, JsError> {
        let _stack = self.enter_stack()?;
        if self.is_wasm_gc_object(target) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        if matches!(self.heap.get(target), Some(Cell::Proxy { .. })) {
            if self.is_host_private_symbol(key) {
                return Ok(false);
            }
            // A trap runs guest code, and the definition is read back through these roots.
            let target = self.heap.root(target);
            let key = self.heap.root(key);
            let descriptor = DescriptorFields::<RootId>::new(&mut self.heap, record);
            let outcome = self.define_proxy_property_record(p, target, key, &descriptor);
            descriptor.release(&mut self.heap);
            self.heap.release_root(key);
            self.heap.release_root(target);
            return outcome;
        }
        // The heap does not move values, so the call roots keep each of them, unchanged,
        // across whatever guest code a deferred namespace or a lazy member runs.
        let start = self.active.call_roots.len();
        self.active.call_roots.extend(
            [target, key]
                .into_iter()
                .chain(record.value)
                .chain(record.get)
                .chain(record.set),
        );
        let outcome = self.define_ordinary_own_property(p, target, key, record);
        self.active.call_roots.truncate(start);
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
        descriptor: DescriptorFields<Value>,
    ) -> Result<Option<bool>, JsError> {
        if matches!(self.heap.get(object), Some(Cell::TypedArray { .. })) {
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
        let current = DescriptorFields::<Value>::from_attributes(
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
        descriptor: DescriptorFields<Value>,
    ) -> Result<bool, JsError> {
        let property = match self.string_key_atom(key) {
            Some(atom) => PropertyKey::string(atom),
            None if self.heap.is_symbol(key) => PropertyKey::symbol(key),
            _ => unreachable!("DefineOwnProperty receives a property key"),
        };
        if let PropertyKey::String(atom) = property {
            self.retire_on_integrity_break(object, atom, &descriptor);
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

    /// A definition that breaks the array-integrity fact (`code_dependencies::space::INTEGRITY`): a
    /// non-writable `length` of an array, or an index made an accessor or setter on any object (an
    /// index accessor on `Array.prototype` or `Object.prototype`, or anywhere in an array's chain).
    /// It retires the readers before the definition is applied; a refused one over-retires, which
    /// is safe.
    fn retire_on_integrity_break(
        &self,
        object: Value,
        atom: Atom,
        descriptor: &DescriptorFields<Value>,
    ) {
        let read_only_length = atom == self.atom.length
            && descriptor.writable == Some(false)
            && self.heap.array(object).is_some();
        let indexed_accessor = (descriptor.get.is_some() || descriptor.set.is_some())
            && super::object_static::array_index(self.atom_name(atom)).is_some();
        if read_only_length || indexed_accessor {
            crate::code_dependencies::retire_integrity();
        }
    }

    /// The answer of a string key that the array's length, an array index or a module
    /// namespace answers itself; `None` leaves the key to the ordinary definition.
    fn define_string_key_answer(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        property: PropertyKey,
        atom: Atom,
        descriptor: DescriptorFields<Value>,
    ) -> Result<Option<bool>, JsError> {
        if self.heap.array(object).is_some()
            && atom == self.atom.length
            && !self
                .object_data(object)
                .is_some_and(|object| object.is_arguments_object(self.heap.extras_arena()))
        {
            return self.define_array_length(p, object, descriptor).map(Some);
        }
        self.settle_string_key_lazy_state(p, object, property, descriptor)?;
        // Every object's index keys live in its indexed store, which `define_array_property` answers.
        if self.is_element_store_owner(object)
            && let Some(index) = super::object_static::array_index(self.atom_name(atom))
        {
            return self
                .define_array_property(object, index as usize, descriptor)
                .map(Some);
        }
        if self
            .object_data(object)
            .is_some_and(|object| object.is_module_namespace(self.heap.extras_arena()))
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
        descriptor: DescriptorFields<Value>,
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
        descriptor: DescriptorFields<Value>,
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
        descriptor: DescriptorFields<Value>,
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
        record: &DescriptorFields<RootId>,
    ) -> Result<bool, JsError> {
        let proxy = self.heap.root_value(proxy).unwrap();
        let Some((target, handler)) = self.proxy_parts(proxy) else {
            unreachable!("proxy definition dispatch")
        };
        self.require_live_proxy(p, handler)?;
        let target = self.heap.root(target);
        let handler = self.heap.root(handler);
        let outcome = self.call_proxy_define_trap(p, target, handler, key, record);
        self.heap.release_root(target);
        self.heap.release_root(handler);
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
        record: &DescriptorFields<RootId>,
    ) -> Result<bool, JsError> {
        let atom = self.trap_atom(ProxyTrap::DefineProperty);
        let object = self.heap.root_value(handler).unwrap();
        let trap = self.get_property(p, object, atom)?;
        if trap.is_undefined() || trap.is_null() {
            let object = self.heap.root_value(target).unwrap();
            let property = self.heap.root_value(key).unwrap();
            return self.define_own_property_record(
                p,
                object,
                property,
                record.resolve(&self.heap),
            );
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy defineProperty trap is not callable".into()));
        }
        let trap = self.heap.root(trap);
        let result = self.run_define_trap(p, trap, handler, target, key, record);
        self.heap.release_root(trap);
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
        record: &DescriptorFields<RootId>,
    ) -> Result<bool, JsError> {
        let descriptor = self.descriptor_object_of(record.resolve(&self.heap))?;
        let descriptor = self.heap.root(descriptor);
        let outcome = (|| {
            let callee = self.heap.root_value(trap).unwrap();
            let receiver = self.heap.root_value(handler).unwrap();
            let object = self.heap.root_value(target).unwrap();
            let property = self.heap.root_value(key).unwrap();
            let view = self.heap.root_value(descriptor).unwrap();
            let result = self.call_value(p, callee, receiver, &[object, property, view])?;
            if !self.truthy(result) {
                return Ok(false);
            }
            self.validate_proxy_define_property_record(p, target, key, record)?;
            Ok(true)
        })();
        self.heap.release_root(descriptor);
        outcome
    }
}
