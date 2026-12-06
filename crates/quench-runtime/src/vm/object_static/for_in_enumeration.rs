//! Object static builtins: for in enumeration.

use super::*;

impl Vm {
    /// The for-in key snapshot of `object` (`Vm::for_in_start`): every enumerable string key
    /// along its prototype chain, each once, in EnumerateObjectProperties order. A chain of
    /// ordinary objects is listed by `shape_for_in_keys` in one walk. Otherwise this walk takes
    /// the chain object by object: an ordinary object's names come from its shape through the
    /// same per-object step (`for_in_ordinary_names`), an exotic one (Proxy, array, typed array,
    /// String wrapper, module namespace) through its own key and [[GetOwnProperty]] reads.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn object_for_in_keys(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<Value, JsError> {
        if let Some(keys) = self.shape_for_in_keys(object) {
            return Ok(keys);
        }
        let mut visited_objects = FxHashMap::default();
        // `JsString` caches its flattened units in a `OnceCell`; `Hash` and `Eq` read only the units.
        #[allow(clippy::mutable_key_type)]
        let mut visited_names = FxHashSet::default();
        let mut keys = Vec::new();
        let mut own_keys = Vec::new();
        let outcome = (|| {
            self.walk_for_in_chain(
                p,
                object,
                &mut visited_objects,
                &mut visited_names,
                &mut keys,
                &mut own_keys,
            )?;
            let elements = keys
                .iter()
                .map(|key| self.core.heap.root_value(*key).unwrap())
                .collect::<Vec<_>>();
            Ok(self.alloc_for_in_key_array(elements.into(), self.prototypes.array_proto))
        })();
        self.release_for_in_roots(visited_objects, own_keys, keys);
        outcome
    }

    /// Releases the roots a for-in snapshot holds: its visited objects, its own keys and its keys.
    fn release_for_in_roots(
        &mut self,
        visited_objects: FxHashMap<Value, RootId>,
        own_keys: Vec<RootId>,
        keys: Vec<RootId>,
    ) {
        for root in visited_objects.into_values().chain(own_keys).chain(keys) {
            self.core.heap.release_root(root);
        }
    }

    /// Walks the prototype chain of `object` for the for-in snapshot, each object once, adding
    /// its names through `collect_ordinary_for_in_names` or `collect_own_for_in_keys`.
    fn walk_for_in_chain(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        visited_objects: &mut FxHashMap<Value, crate::heap::RootId>,
        visited_names: &mut FxHashSet<crate::vm::wtf16::JsString>,
        keys: &mut Vec<crate::heap::RootId>,
        own_keys: &mut Vec<crate::heap::RootId>,
    ) -> Result<(), JsError> {
        let mut current = object;
        while !current.is_null() && !visited_objects.contains_key(&current) {
            let current_root = self.core.heap.root(current);
            visited_objects.insert(current, current_root);
            if self.shape_lists_enumerable_keys(self.core.heap.root_value(current_root).unwrap()) {
                self.collect_ordinary_for_in_names(
                    self.core.heap.root_value(current_root).unwrap(),
                    visited_names,
                    keys,
                );
            } else {
                self.collect_own_for_in_keys(p, current_root, visited_names, keys, own_keys)?;
            }
            current =
                self.object_get_prototype_of(p, self.core.heap.root_value(current_root).unwrap())?;
        }
        Ok(())
    }

    /// Adds the names of `object`, an ordinary object whose shape lists its keys, to the for-in
    /// snapshot: each name once, and each enumerable one rooted into `keys`.
    fn collect_ordinary_for_in_names(
        &mut self,
        object: Value,
        visited_names: &mut FxHashSet<crate::vm::wtf16::JsString>,
        keys: &mut Vec<RootId>,
    ) {
        // No guest code runs for an ordinary object, so its names are held unrooted
        // until each is rooted as a key.
        for (atom, enumerable) in self.for_in_ordinary_names(object) {
            let name = self.atom_string(atom);
            let Some(text) = self.core.heap.string(name) else {
                continue;
            };
            let text = text.clone();
            if visited_names.contains(&text) {
                continue;
            }
            visited_names.insert(text);
            if enumerable {
                keys.push(self.core.heap.root(name));
            }
        }
    }

    /// Adds the names of `current_root`'s object, read through its own keys and
    /// [[GetOwnProperty]], to the for-in snapshot as `collect_ordinary_for_in_names` does.
    /// `own_keys` holds the rooted own keys until they are released.
    fn collect_own_for_in_keys(
        &mut self,
        p: &ResidualProgram,
        current_root: RootId,
        visited_names: &mut FxHashSet<crate::vm::wtf16::JsString>,
        keys: &mut Vec<RootId>,
        own_keys: &mut Vec<RootId>,
    ) -> Result<(), JsError> {
        let object = self.core.heap.root_value(current_root).unwrap();
        *own_keys = self
            .object_own_key_values(p, object)?
            .into_iter()
            .map(|key| self.core.heap.root(key))
            .collect();
        for key in own_keys.iter() {
            let Some(name) = self
                .core
                .heap
                .string(self.core.heap.root_value(*key).unwrap())
            else {
                continue;
            };
            let name = name.clone();
            if visited_names.contains(&name) {
                continue;
            }
            let Some(enumerable) =
                self.own_property_enumerable(p, object, self.core.heap.root_value(*key).unwrap())?
            else {
                continue;
            };
            visited_names.insert(name);
            if enumerable {
                keys.push(
                    self.core
                        .heap
                        .root(self.core.heap.root_value(*key).unwrap()),
                );
            }
        }
        for root in own_keys.drain(..) {
            self.core.heap.release_root(root);
        }
        Ok(())
    }

    pub(super) fn for_in_ordinary_names(&self, object: Value) -> Vec<(Atom, bool)> {
        self.own_named_slots(object)
            .into_iter()
            .map(|(atom, slot)| (atom, self.own_slot_enumerable(object, atom, slot)))
            .collect()
    }

    /// The enumerability of `object`'s own key `atom` at `slot`, read from the slot's attributes.
    /// A slot without attributes of its own is a side descriptor, or enumerable by default.
    pub(in crate::vm) fn own_slot_enumerable(
        &self,
        object: Value,
        atom: Atom,
        slot: usize,
    ) -> bool {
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

    #[quench_macros::test_visible]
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
        if !matches!(self.core.heap.get(current), Some(Cell::Proxy { .. }))
            && let Some(enumerable) = self.own_property_enumerable(p, current, key)?
        {
            return Ok(enumerable);
        }
        let key = self.core.heap.root(key);
        let mut visited_objects = FxHashMap::default();
        let outcome = (|| {
            while !current.is_null() && !visited_objects.contains_key(&current) {
                let current_root = self.core.heap.root(current);
                visited_objects.insert(current, current_root);
                if let Some(enumerable) = self.own_property_enumerable(
                    p,
                    self.core.heap.root_value(current_root).unwrap(),
                    self.core.heap.root_value(key).unwrap(),
                )? {
                    return Ok(enumerable);
                }
                current = self
                    .object_get_prototype_of(p, self.core.heap.root_value(current_root).unwrap())?;
            }
            Ok(false)
        })();
        for root in visited_objects.into_values().chain([key]) {
            self.core.heap.release_root(root);
        }
        outcome
    }
}
