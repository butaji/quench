use super::enumerable_key_memo::EnumerableSlots;
use super::operations::ArrayLikeElementKind;
use super::property_key::PropertyKey;
use super::*;

mod property_copy;
mod symbol_set;

const INTERNAL_PROPERTY_PREFIX: &str = "\0quench:";

#[quench_macros::test_visible]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PropertyCopyKind {
    Set,
    CreateDataProperty,
}

/// Properties a plain copy (`Vm::copy_plain_properties`) gathers before it writes any, without
/// allocating their list.
pub(super) const PLAIN_COPY_INLINE_PROPERTIES: usize = 16;

/// Where a plain copy writes one property of its target: a new property, or the slot of the
/// target's own property of that key.
#[derive(Clone, Copy)]
enum PlainCopyWrite {
    Add,
    Slot(usize),
}

impl Vm {
    pub(super) fn is_host_private_symbol(&self, key: Value) -> bool {
        matches!(self.core.heap.symbol_data(key), Some(data)
            if data.kind == crate::heap::SymbolKind::HostPrivate)
    }

    /// A new array of `elements`, in a young run where one is free (`Heap::alloc_literal_array_from_parts`).
    pub(super) fn array_of(&mut self, elements: &[Value]) -> Value {
        self.core
            .heap
            .alloc_literal_array_from_parts(self.prototypes.array_proto, &[elements])
    }

    fn is_internal_property_name(&self, atom: Atom) -> bool {
        self.atom_class(atom).contains(AtomClass::INTERNAL)
            && self.atom_name(atom).starts_with(INTERNAL_PROPERTY_PREFIX)
    }

    /// The shape-held string keys `object` owns, each with its slot, in own-key order
    /// (`ordered_shape`), without the engine-internal names.
    pub(super) fn own_named_slots(&self, object: Value) -> Vec<(Atom, usize)> {
        let Some(data) = self.object_data(object) else {
            return Vec::new();
        };
        self.ordered_shape(data)
            .into_iter()
            .filter(|(atom, slot)| {
                self.core.heap.property_get(data, *slot).is_some()
                    && !self.is_internal_property_name(*atom)
            })
            .collect()
    }

    pub(super) fn own_named_keys(&self, object: Value) -> Vec<Atom> {
        self.own_named_slots(object)
            .into_iter()
            .map(|(atom, _)| atom)
            .collect()
    }

    /// The engine-internal names an object owns, hidden from every key enumeration.
    pub(super) fn internal_named_keys(&self, object: Value) -> Vec<Atom> {
        let Some(data) = self.object_data(object) else {
            return Vec::new();
        };
        self.ordered_shape(data)
            .into_iter()
            .filter(|(atom, slot)| {
                self.core.heap.property_get(data, *slot).is_some()
                    && self.is_internal_property_name(*atom)
            })
            .map(|(atom, _)| atom)
            .collect()
    }

    /// The own symbol keys of an ordinary `object` of `shape`, in order: the shape's symbol keys
    /// the object still holds, but the host's private ones.
    fn ordinary_own_symbol_keys(&self, object: Value, shape: u32) -> Vec<Value> {
        self.shape_keys(shape)
            .iter()
            .filter_map(|key| key.symbol_value())
            .filter(|symbol| {
                !self.is_host_private_symbol(*symbol)
                    && self.symbol_property(object, *symbol).is_some()
            })
            .collect()
    }

    pub(super) fn ordinary_own_key_values(
        &mut self,
        object: Value,
        include_indices: bool,
    ) -> Vec<Value> {
        let mut values = if include_indices {
            self.indexed_name_keys(object).unwrap_or_default()
        } else if self.core.heap.array(object).is_some() && self.own_array_length(object).is_some()
        {
            // Array length is a virtual own string key, not an array index.
            // Keep it before named properties without expanding element keys.
            vec![self.core.heap.alloc_string("length".into())]
        } else {
            Vec::new()
        };
        let Some(data) = self.object_data(object) else {
            return values;
        };
        let shape = data.shape();
        let strings = self
            .own_named_keys(object)
            .into_iter()
            .filter(|atom| {
                include_indices
                    || super::object_static::array_index(self.atom_name(*atom)).is_none()
            })
            .collect::<Vec<_>>();
        let symbols = self.ordinary_own_symbol_keys(object, shape);
        values.extend(strings.into_iter().map(|atom| self.atom_string(atom)));
        values.extend(symbols);
        values
    }

    #[quench_macros::test_visible]
    pub(super) fn proxy_own_keys(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
    ) -> Result<Vec<Value>, JsError> {
        let _stack = self.enter_stack()?;
        let Some((target, handler)) = self.proxy_parts(proxy) else {
            unreachable!("Proxy own-key dispatch");
        };
        if handler.is_null() {
            return Err(self.type_error(p, "cannot access a revoked proxy".into()));
        }
        let proxy = self.core.heap.root(proxy);
        let target = self.core.heap.root(target);
        let handler = self.core.heap.root(handler);
        let mut keys = Vec::new();
        let mut target_keys = Vec::new();
        let outcome = self.proxy_own_keys_outcome(p, handler, target, &mut keys, &mut target_keys);
        for root in keys
            .into_iter()
            .chain(target_keys)
            .chain([proxy, target, handler])
        {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// The keys `proxy_own_keys` returns: the `ownKeys` trap's result checked against the
    /// target, or the target's own keys when there is no trap. `keys` and `target_keys` hold the
    /// rooted keys of the trap's result and of the target, which the caller releases.
    fn proxy_own_keys_outcome(
        &mut self,
        p: &ResidualProgram,
        handler: crate::heap::RootId,
        target: crate::heap::RootId,
        keys: &mut Vec<crate::heap::RootId>,
        target_keys: &mut Vec<crate::heap::RootId>,
    ) -> Result<Vec<Value>, JsError> {
        let trap_atom = self.trap_atom(ProxyTrap::OwnKeys);
        let trap = self.get_property(p, self.core.heap.root_value(handler).unwrap(), trap_atom)?;
        if trap.is_undefined() || trap.is_null() {
            return self.object_own_key_values(p, self.core.heap.root_value(target).unwrap());
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy ownKeys trap is not callable".into()));
        }
        *keys = self.call_proxy_own_keys_trap(p, trap, handler, target)?;
        self.check_proxy_own_keys_duplicates(p, keys)?;
        let extensible =
            self.object_is_extensible(p, &[self.core.heap.root_value(target).unwrap()])?;
        let extensible = self.truthy(extensible);
        let own = self.object_own_key_values(p, self.core.heap.root_value(target).unwrap())?;
        *target_keys = own
            .into_iter()
            .map(|key| self.core.heap.root(key))
            .collect();
        let required = self.proxy_required_own_keys(p, target, extensible, target_keys)?;
        self.check_proxy_required_keys(p, keys, &required)?;
        if !extensible && keys.len() != target_keys.len() {
            return Err(self.type_error(
                p,
                "proxy ownKeys trap changed the keys of a sealed target".into(),
            ));
        }
        Ok(keys
            .iter()
            .map(|key| self.core.heap.root_value(*key).unwrap())
            .filter(|key| !self.is_host_private_symbol(*key))
            .collect())
    }

    /// Calls the `ownKeys` `trap` on `handler` with `target` and roots the keys of its
    /// array-like result.
    fn call_proxy_own_keys_trap(
        &mut self,
        p: &ResidualProgram,
        trap: Value,
        handler: crate::heap::RootId,
        target: crate::heap::RootId,
    ) -> Result<Vec<crate::heap::RootId>, JsError> {
        let result = self.call_value(
            p,
            trap,
            self.core.heap.root_value(handler).unwrap(),
            &[self.core.heap.root_value(target).unwrap()],
        )?;
        Ok(self
            .create_list_from_array_like(p, result, ArrayLikeElementKind::PropertyKey)?
            .into_iter()
            .map(|key| self.core.heap.root(key))
            .collect())
    }

    /// The `ownKeys` invariant of a trap result: no key is listed twice.
    fn check_proxy_own_keys_duplicates(
        &mut self,
        p: &ResidualProgram,
        keys: &[crate::heap::RootId],
    ) -> Result<(), JsError> {
        for (index, key) in keys.iter().enumerate() {
            if keys[..index].iter().any(|previous| {
                self.same_property_key(
                    self.core.heap.root_value(*previous).unwrap(),
                    self.core.heap.root_value(*key).unwrap(),
                )
            }) {
                return Err(
                    self.type_error(p, "proxy ownKeys result contains duplicate keys".into())
                );
            }
        }
        Ok(())
    }

    /// The target keys the `ownKeys` invariant requires a trap result to list: each non-configurable
    /// own key of the target, and every own key of a non-extensible target.
    fn proxy_required_own_keys(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        extensible: bool,
        target_keys: &[crate::heap::RootId],
    ) -> Result<Vec<crate::heap::RootId>, JsError> {
        let mut required = Vec::new();
        for key in target_keys {
            let descriptor = self.object_get_own_property_descriptor(
                p,
                &[
                    self.core.heap.root_value(target).unwrap(),
                    self.core.heap.root_value(*key).unwrap(),
                ],
            )?;
            if !extensible
                || (!descriptor.is_undefined()
                    && !self
                        .descriptor_flag(descriptor, self.atom_state.runtime_atoms.configurable))
            {
                required.push(*key);
            }
        }
        Ok(required)
    }

    /// Throws when a required key of the target is missing from the trap result `keys`.
    fn check_proxy_required_keys(
        &mut self,
        p: &ResidualProgram,
        keys: &[crate::heap::RootId],
        required: &[crate::heap::RootId],
    ) -> Result<(), JsError> {
        for &key in required {
            if !keys.iter().any(|listed| {
                self.same_property_key(
                    self.core.heap.root_value(*listed).unwrap(),
                    self.core.heap.root_value(key).unwrap(),
                )
            }) {
                let key_text = self
                    .coerce_js_string(p, self.core.heap.root_value(key).unwrap())?
                    .to_string();
                return Err(self.type_error(
                    p,
                    format!("'ownKeys' on proxy: trap result did not include '{key_text}'"),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn object_own_key_values(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<Vec<Value>, JsError> {
        let keys = self.object_own_keys(p, object)?;
        Ok(self
            .heap
            .array_elements(keys)
            .map_or_else(Vec::new, |elements| {
                elements
                    .iter()
                    .filter(|key| {
                        !self
                            .heap
                            .string(*key)
                            .is_some_and(|name| name.host_string().starts_with("\0quench:"))
                    })
                    .collect()
            }))
    }

    pub(super) fn same_property_key(&self, left: Value, right: Value) -> bool {
        if let (Some(l), Some(r)) = (self.core.heap.string(left), self.core.heap.string(right)) {
            return l == r;
        }
        self.core.heap.is_symbol(left) && self.core.heap.is_symbol(right) && left == right
    }

    pub(super) fn symbol_property(&self, object: Value, key: Value) -> Option<Value> {
        let data = self.object_data(object)?;
        let slot = self.property_shape_slot(data.shape(), PropertyKey::symbol(key))?;
        self.slot_data_value(data, slot)
    }

    pub(super) fn object_symbols(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<Value, JsError> {
        if matches!(self.core.heap.get(object), Some(Cell::Proxy { .. })) {
            let values: Vec<Value> = self
                .object_own_key_values(p, object)?
                .into_iter()
                .filter(|key| self.core.heap.is_symbol(*key))
                .collect();
            return Ok(self.array_of(&values));
        }
        // An ordinary object's symbol keys are its shape's: no string key is made for them.
        let target = self.box_object(object)?;
        self.evaluate_deferred_namespace_for_key(p, target, None)?;
        self.complete_lazy_keys(p, target)?;
        let symbols = match self.object_data(target) {
            Some(data) => self.ordinary_own_symbol_keys(target, data.shape()),
            None => Vec::new(),
        };
        Ok(self.array_of(&symbols))
    }

    pub(super) fn object_own_keys(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<Value, JsError> {
        if matches!(self.core.heap.get(object), Some(Cell::Proxy { .. })) {
            let keys = self.proxy_own_keys(p, object)?;
            return Ok(self.array_of(&keys));
        }
        let target = self.box_object(object)?;
        self.evaluate_deferred_namespace_for_key(p, target, None)?;
        self.complete_lazy_keys(p, target)?;
        let values = self.ordinary_own_key_values(target, true);
        Ok(self.array_of(&values))
    }
}

/// A host-private symbol property's attributes when a store defines it
/// (`set_symbol_property_with_receiver`): a data property hidden from enumeration.
const HOST_PRIVATE_DATA_ATTRIBUTES: DataAttributes = DataAttributes {
    writable: true,
    enumerable: false,
    configurable: true,
};
