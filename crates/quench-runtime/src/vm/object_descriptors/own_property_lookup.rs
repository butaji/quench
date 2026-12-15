//! object descriptor builtins: own property lookup.

use super::*;
use quench_edge::ShapeId;

impl Vm {
    /// [[GetOwnProperty]] of a non-Proxy object for a property key, as its value and
    /// attributes. A lazy data property reports its data descriptor, so it materializes first;
    /// its attributes alone (as enumeration reads them, `ordinary_own_property`) need no value.
    /// The caller keeps `target` and `key` rooted.
    pub(in crate::vm) fn ordinary_get_own_property(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Option<(Value, PropertyAttributes)>, JsError> {
        if let (Some(atom), Some(name)) =
            (self.string_key_atom(key), self.heap.string(key))
        {
            // A lazy data property is an accessor whose getter is its member: only a property
            // found as one needs its group materialized and the lookup made again.
            let found = self.ordinary_own_string_property(p, target, &name, atom)?;
            let lazy = found.is_some_and(|(_, attributes)| {
                attributes.accessor
                    && attributes
                        .getter
                        .is_some_and(|getter| self.lazy_member(getter).is_some())
            });
            if !lazy {
                return Ok(found);
            }
            self.materialize_lazy_data_property(p, target, PropertyKey::string(atom))?;
            return self.ordinary_own_string_property(p, target, &name, atom);
        }
        if self.heap.is_symbol(key) {
            self.materialize_lazy_data_property(p, target, PropertyKey::symbol(key))?;
        }
        self.ordinary_own_property(p, target, key)
    }

    /// An own property of a non-Proxy object as its value and attributes,
    /// without allocating a descriptor object. `key` is a property key.
    pub(in crate::vm) fn ordinary_own_property(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Option<(Value, PropertyAttributes)>, JsError> {
        if self.heap.is_symbol(key) {
            let Some(value) = self.symbol_property(target, key) else {
                return Ok(None);
            };
            let attributes = self
                .property_attributes(target, PropertyKey::symbol(key))
                .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
            return Ok(Some((value, attributes)));
        }
        let (Some(atom), Some(key)) = (self.string_key_atom(key), self.heap.string(key))
        else {
            unreachable!("ToPropertyKey returns a string or symbol")
        };
        self.ordinary_own_string_property(p, target, &key, atom)
    }

    /// `ordinary_own_property` of a string key, interned as `atom`.
    pub(super) fn ordinary_own_string_property(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: &crate::vm::wtf16::JsString,
        atom: Atom,
    ) -> Result<Option<(Value, PropertyAttributes)>, JsError> {
        self.evaluate_deferred_namespace_for_key(p, target, Some(PropertyKey::string(atom)))?;
        if let Some(own) = self.array_length_own(target, atom) {
            return Ok(Some(own));
        }
        if let Some(own) = self.typed_array_own(target, key) {
            return Ok(own);
        }
        if let Some(own) = self.array_element_own(target, key, atom) {
            return Ok(Some(own));
        }
        self.plain_own_string_property(p, target, atom)
    }

    /// The own `length` of the array `target` for `atom`, with its attributes but no enumerability.
    fn array_length_own(&self, target: Value, atom: Atom) -> Option<(Value, PropertyAttributes)> {
        if atom != self.atom.length {
            return None;
        }
        let length = self.own_array_length(target)?;
        let length_attributes = self
            .property_attributes(target, PropertyKey::string(self.atom.length))
            .expect("array length has attributes");
        Some((
            Value::number(length as f64),
            PropertyAttributes {
                enumerable: false,
                ..length_attributes
            },
        ))
    }

    /// The own property of the typed array `target` that the string `key` names: an in-range
    /// element, or the absence of one for an invalid index. `None` where `key` is no canonical
    /// numeric key, or `target` is no typed array.
    fn typed_array_own(
        &mut self,
        target: Value,
        key: &crate::vm::wtf16::JsString,
    ) -> Option<Option<(Value, PropertyAttributes)>> {
        if !self.heap.get(target).is_some_and(Cell::is_typed_array) {
            return None;
        }
        match Self::typed_array_index_key(key.host_string()) {
            TypedArrayIndexKey::Index(index)
                if self
                    .typed_array_length(target)
                    .is_some_and(|length| index < length) =>
            {
                let value = self
                    .typed_array_get(target, index)
                    .unwrap_or(Value::UNDEFINED);
                Some(Some((value, DEFAULT_PROPERTY_ATTRIBUTES)))
            }
            TypedArrayIndexKey::Invalid | TypedArrayIndexKey::Index(_) => Some(None),
            TypedArrayIndexKey::NotCanonical => None,
        }
    }

    /// The own element of `target` that the array index `key` names, held in its indexed store
    /// (dense or sparse) or as a string's unit, with the attributes of `atom`. An accessor answers
    /// `undefined` with its attributes. `None` where `key` is no array index or no element is held.
    fn array_element_own(
        &mut self,
        target: Value,
        key: &crate::vm::wtf16::JsString,
        atom: Atom,
    ) -> Option<(Value, PropertyAttributes)> {
        let index = super::super::object_static::array_index(key.host_string())? as usize;
        let attributes = self
            .property_attributes(target, PropertyKey::string(atom))
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
        if attributes.accessor {
            return Some((Value::UNDEFINED, attributes));
        }
        let value = self
            .heap
            .indexed_present_element(target, index)
            .or_else(|| {
                self.heap
                    .sparse_get(target, index)
                    .filter(|value| !value.is_deleted())
            })
            .or_else(|| self.string_index_value(target, index));
        value.map(|value| (value, attributes))
    }

    /// The own data property `atom` of `target` that no index or element step answered: a module
    /// namespace's binding (which may evaluate), or the shape's own value, writable as its attributes
    /// say, and always writable for a namespace.
    fn plain_own_string_property(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
    ) -> Result<Option<(Value, PropertyAttributes)>, JsError> {
        let value = if self
            .object_data(target)
            .is_some_and(|object| object.is_module_namespace(self.heap.extras_arena()))
        {
            self.module_namespace_value(p, target, atom)?
        } else {
            self.own_property(target, atom)
        };
        let Some(value) = value else {
            return Ok(None);
        };
        let attributes = self
            .property_attributes(target, PropertyKey::string(atom))
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
        let writable = self
            .object_data(target)
            .is_some_and(|object| object.is_module_namespace(self.heap.extras_arena()))
            || attributes.writable;
        Ok(Some((
            value,
            PropertyAttributes {
                writable,
                ..attributes
            },
        )))
    }

    /// `hasOwnProperty` or `propertyIsEnumerable` (`native`) of a string key on an object
    /// whose own lookup runs no guest code: neither a Proxy (traps) nor a module namespace
    /// (a deferred one evaluates its module; a binding may be uninitialized). ToPropertyKey
    /// of a string is the string, so the answer is the general path's
    /// (`own_property_enumerable`); `None` leaves the call to it.
    pub fn plain_own_property_query(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        key: Value,
    ) -> Option<Value> {
        let found = if native == Native::ObjectPrototypeHasOwnProperty {
            self.plain_own_query::<false>(p, receiver, key)?
        } else {
            self.plain_own_query::<true>(p, receiver, key)?
        };
        let holds = found == Some(true);
        Some(if holds { Value::TRUE } else { Value::FALSE })
    }

    /// A present string-keyed own property's query answer, or absent (`Some(None)`).
    /// Presence needs only the slot; enumerability also reads its attributes. The query
    /// kind is bound by the caller, so presence reads no descriptor metadata.
    /// Exotics keep their shared descriptor operation; effectful lookups decline.
    pub(super) fn plain_own_query<const ENUMERABLE: bool>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
    ) -> Option<Option<bool>> {
        match self.heap.ordinary_object(object) {
            Some(data) => {
                if data.is_module_namespace(&self.heap.extras_arena) || self.heap.object_deferred_module(object).is_some() {
                    return None;
                }
                if !data.is_arguments_object(&self.heap.extras_arena) && self.heap.object_boxed_primitive(object).is_none() {
                    let shape = data.shape();
                    return self.shape_own_query::<ENUMERABLE>(shape, key);
                }
            }
            None => {
                if self.declines_non_ordinary(object) {
                    return None;
                }
            }
        }
        let text = self.heap.string(key)?;
        let atom = self.string_key_atom(key)?;
        let found = self
            .ordinary_own_string_property(p, object, &text, atom)
            .ok()?;
        Some(found.map(|(_, attributes)| !ENUMERABLE || attributes.enumerable))
    }

    /// Whether a non-ordinary object leaves the plain query: a proxy, or any object that is not a plain
    /// object data record (a module namespace or deferred module).
    fn declines_non_ordinary(&mut self, object: Value) -> bool {
        matches!(self.heap.get(object), Some(Cell::Proxy { .. }))
            || !self.object_data(object).is_some_and(|data| {
                !data.is_module_namespace(&self.heap.extras_arena) && self.heap.object_deferred_module(object).is_none()
            })
    }

    /// `plain_own_query` of an ordinary object other than an arguments object or a primitive wrapper (a
    /// String wrapper's indices are virtual), from its
    /// `shape` alone: presence reads the slot, enumerability also its attributes. An index key
    /// is in no shape, so it declines to the indexed store.
    pub(super) fn shape_own_query<const ENUMERABLE: bool>(
        &mut self,
        shape: ShapeId,
        key: Value,
    ) -> Option<Option<bool>> {
        let atom = self.string_key_atom(key)?;
        if self.is_array_index_atom(atom) {
            return None;
        }
        let slot = self.shape_slot(shape, atom);
        Some(if ENUMERABLE {
            slot.and_then(|slot| self.shape_slot_attributes(shape, slot))
                .map(|attributes| attributes.enumerable)
        } else {
            slot.map(|_| true)
        })
    }

    /// Whether `key` is an own enumerable property of `target`; `None` when it
    /// is not an own property. Proxies answer through their traps.
    pub(in crate::vm) fn own_property_enumerable(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Option<bool>, JsError> {
        // A primitive's own properties are its wrapper's, as GetOwnProperty of ToObject sees
        // them: a string's indices and `length`.
        let target = self.box_object(target)?;
        if matches!(self.heap.get(target), Some(Cell::Proxy { .. })) {
            let descriptor = self.object_get_own_property_descriptor(p, &[target, key])?;
            return Ok((!descriptor.is_undefined())
                .then(|| self.descriptor_flag(descriptor, self.atom.runtime.enumerable)));
        }
        // A deferred module namespace evaluates its module on first access.
        let roots = [self.heap.root(target), self.heap.root(key)];
        let found = self.ordinary_own_property(p, target, key);
        roots.into_iter().for_each(|root| {
            self.heap.release_root(root);
        });
        Ok(found?.map(|(_, attributes)| attributes.enumerable))
    }
}
