//! Object static builtins: for in enumeration.

use super::*;

impl Vm {
    /// The for-in key snapshot of `object` (`Vm::for_in_start`): every enumerable string key
    /// along its prototype chain, each once, in EnumerateObjectProperties order. A chain of
    /// ordinary objects is listed by `shape_for_in_keys` in one walk. Otherwise this walk takes
    /// the chain object by object: an ordinary object's names come from its shape through the
    /// same per-object step (`for_in_ordinary_names`), an exotic one (Proxy, array, typed array,
    /// String wrapper, module namespace) through its own key and [[GetOwnProperty]] reads.
    pub(in crate::vm) fn object_for_in_keys(&mut self, p: &ResidualProgram, object: Value) -> Result<Value, JsError> {
        if let Some(keys) = self.shape_for_in_keys(object) {
            return Ok(keys);
        }
        let mut current = object;
        let mut visited_objects = FxHashMap::default();
        // `JsString` caches its flattened units in a `OnceCell`; `Hash` and `Eq` read only the units.
        #[allow(clippy::mutable_key_type)]
        let mut visited_names = FxHashSet::default();
        let mut keys = Vec::new();
        let mut own_keys = Vec::new();
        let outcome = (|| {
            while !current.is_null() && !visited_objects.contains_key(&current) {
                let current_root = self.heap.root(current);
                visited_objects.insert(current, current_root);
                if self.shape_lists_enumerable_keys(self.heap.root_value(current_root).unwrap()) {
                    // No guest code runs for an ordinary object, so its names are held unrooted
                    // until each is rooted as a key.
                    for (atom, enumerable) in self.for_in_ordinary_names(self.heap.root_value(current_root).unwrap()) {
                        let name = self.atom_string(atom);
                        let Some(text) = self.heap.string(name) else {
                            continue;
                        };
                        let text = text.clone();
                        if visited_names.contains(&text) {
                            continue;
                        }
                        visited_names.insert(text);
                        if enumerable {
                            keys.push(self.heap.root(name));
                        }
                    }
                } else {
                    own_keys = self
                        .object_own_key_values(p, self.heap.root_value(current_root).unwrap())?
                        .into_iter()
                        .map(|key| self.heap.root(key))
                        .collect();
                    for key in &own_keys {
                        let Some(name) = self.heap.string(self.heap.root_value(*key).unwrap())
                        else {
                            continue;
                        };
                        let name = name.clone();
                        if visited_names.contains(&name) {
                            continue;
                        }
                        let Some(enumerable) = self.own_property_enumerable(
                            p,
                            self.heap.root_value(current_root).unwrap(),
                            self.heap.root_value(*key).unwrap(),
                        )?
                        else {
                            continue;
                        };
                        visited_names.insert(name);
                        if enumerable {
                            keys.push(self.heap.root(self.heap.root_value(*key).unwrap()));
                        }
                    }
                    for root in own_keys.drain(..) {
                        self.heap.release_root(root);
                    }
                }
                current =
                    self.object_get_prototype_of(p, self.heap.root_value(current_root).unwrap())?;
            }
            let elements = keys
                .iter()
                .map(|key| self.heap.root_value(*key).unwrap())
                .collect::<Vec<_>>();
            Ok(self.alloc_for_in_key_array(elements.into(), self.array_proto))
        })();
        for root in visited_objects.into_values().chain(own_keys).chain(keys) {
            self.heap.release_root(root);
        }
        outcome
    }

    /// The own string names of ordinary `object` as atoms with their enumerability, in
    /// OrdinaryOwnPropertyKeys order: the per-object step of a for-in walk (`shape_for_in_keys`,
    /// `object_for_in_keys`), read from the shape's slots alone.
    pub(super) fn for_in_ordinary_names(&self, object: Value) -> Vec<(Atom, bool)> {
        self.own_named_slots(object)
            .into_iter()
            .map(|(atom, slot)| (atom, self.own_slot_enumerable(object, atom, slot)))
            .collect()
    }

    /// The enumerability of `object`'s own key `atom` at `slot`, read from the slot's attributes.
    /// A slot without attributes of its own is a side descriptor, or enumerable by default.
    pub(in crate::vm) fn own_slot_enumerable(&self, object: Value, atom: Atom, slot: usize) -> bool {
        let Some(data) = self.object_data(object) else {
            return true;
        };
        match self.slot_attributes(data, slot) {
            Some(attributes) => attributes.enumerable,
            None => self
                .side_descriptor(object, PropertyKey::string(atom))
                .is_none_or(|attributes| attributes.enumerable),
        }
    }

    pub(in crate::vm) fn object_for_in_key_is_enumerable(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        key: Value,
    ) -> Result<bool, JsError> {
        if source.is_null() || source.is_undefined() {
            return Ok(false);
        }
        let mut current = self.box_object(source)?;
        if !matches!(self.heap.get(current), Some(Cell::Proxy { .. }))
            && let Some(enumerable) = self.own_property_enumerable(p, current, key)?
        {
            return Ok(enumerable);
        }
        let key = self.heap.root(key);
        let mut visited_objects = FxHashMap::default();
        let outcome = (|| {
            while !current.is_null() && !visited_objects.contains_key(&current) {
                let current_root = self.heap.root(current);
                visited_objects.insert(current, current_root);
                if let Some(enumerable) = self.own_property_enumerable(
                    p,
                    self.heap.root_value(current_root).unwrap(),
                    self.heap.root_value(key).unwrap(),
                )? {
                    return Ok(enumerable);
                }
                current =
                    self.object_get_prototype_of(p, self.heap.root_value(current_root).unwrap())?;
            }
            Ok(false)
        })();
        for root in visited_objects.into_values().chain([key]) {
            self.heap.release_root(root);
        }
        outcome
    }
}
