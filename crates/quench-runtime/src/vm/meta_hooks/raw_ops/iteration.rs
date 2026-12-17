//! Stateless table iteration shares the raw lookup continuation. A pending
//! member crosses the effect boundary only when iteration reaches its key.
use super::*;
use quench_edge::ShapeId;
use quench_rows::SlotIndex;

type Next = Option<(Value, OwnRead)>;

fn ready_entry((key, value): (Value, Value)) -> (Value, OwnRead) {
    (key, OwnRead::Ready(value))
}

fn invalid_key() -> JsError {
    JsError("invalid key to 'next'".into())
}

impl Vm {
    /// The intrinsic cannot enter an initializer. Decline before any effects.
    pub(in crate::vm) fn try_next_raw_entry(
        &mut self,
        target: Value,
        key: Value,
    ) -> Option<Option<(Value, Value)>> {
        match self.probe_next_entry(target, key).ok()? {
            Some((key, read)) => Some(Some((key, read.ready()?))),
            None => Some(None),
        }
    }

    pub(crate) fn next_raw_entry(
        &mut self,
        target: Value,
        mut key: Value,
    ) -> Result<Option<(Value, Value)>, JsError> {
        while let Some((next, read)) = self.probe_next_entry(target, key)? {
            if let OwnRead::Ready(value) = read {
                return Ok(Some((next, value)));
            }
            let program = self.embedding_program()?;
            let value = self.with_call_roots([target, next], |vm| {
                vm.finish_own_read(&program, target, read)
            })?;
            if !value.is_undefined() {
                return Ok(Some((next, value)));
            }
            key = next;
        }
        Ok(None)
    }

    /// Returns the next live `(key, value)` pair of `target` after `key`.
    fn probe_next_entry(&mut self, target: Value, key: Value) -> Result<Next, JsError> {
        if self.object_data(target).is_none() {
            return Err(JsError("bad argument #1 to 'next' (table expected)".into()));
        }
        if key.is_undefined() || key.is_deleted() {
            return Ok(self.next_from_dense(target, 0));
        }
        if let Some(slot) = self.next_dense_slot(target, key) {
            return Ok(self.next_from_dense(target, slot + 1));
        }
        if self.heap.is_string(key) {
            return self.next_after_string_key(target, key);
        }
        self.next_after_map_key(target, key)
    }

    fn next_dense_slot(&self, target: Value, key: Value) -> Option<usize> {
        let slot = self.value_to_one_based_slot(key)?;
        let norm = self.normalize_table_key(key)?;
        let object = self.heap.object(target)?;
        let is_array = object.is_array();
        (object.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
            && slot
                < object.element_len_where(
                    is_array,
                    &self.heap.extras_arena,
                    &self.heap.element_arena,
                )
            && (!self.heap.object_has_value_keys(target)
                || self.heap.object_value_key_get(target, norm).is_none()))
        .then_some(slot)
    }

    fn next_from_dense(&mut self, target: Value, start_slot: usize) -> Next {
        if let Some(object) = self.heap.object(target)
            && object.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
        {
            let is_array = object.is_array();
            let dense_len = object.element_len_where(
                is_array,
                &self.heap.extras_arena,
                &self.heap.element_arena,
            );
            for slot in start_slot..dense_len {
                if let Some(val) = object
                    .element_at_where(
                        is_array,
                        slot,
                        &self.heap.extras_arena,
                        &self.heap.element_arena,
                    )
                    .filter(|v| !v.is_deleted())
                {
                    let key_val = self.exact_int64((slot + 1) as i64);
                    return Some(ready_entry((key_val, val)));
                }
            }
        }
        let shape = self.object_data(target)?.shape();
        self.next_from_shape_start(target, shape, 0)
    }

    fn next_from_shape_start(&mut self, target: Value, shape: ShapeId, start: usize) -> Next {
        if let Some((atom, val)) = self.next_live_shape_entry(target, shape, start) {
            return Some((self.atom_string(atom), val));
        }
        self.first_map_entry(target)
    }

    fn first_map_entry(&self, target: Value) -> Next {
        self.object_data(target)?
            .value_key_first(self.heap.extras_arena())
            .map(ready_entry)
    }

    fn live_entry(&self, target: Value, atom: Atom, slot: SlotIndex) -> Option<OwnRead> {
        let value = self.slot_data_value(self.object_data(target)?, slot)?;
        match self.classify_own_data(target, PropertyKey::string(atom), value) {
            OwnRead::Ready(value) if value.is_undefined() => None,
            read => Some(read),
        }
    }

    fn next_live_shape_entry(
        &self,
        target: Value,
        shape: ShapeId,
        start: usize,
    ) -> Option<(Atom, OwnRead)> {
        let entries = &self.shape_lookup_index(shape).entries;
        for &(prop_key, slot) in entries.get(start..)? {
            let PropertyKey::String(atom) = prop_key else {
                continue;
            };
            if slot == crate::vm::shape_lookup::VACANT_SLOT || self.is_internal_property_name(atom)
            {
                continue;
            }
            if let Some(val) = self.live_entry(target, atom, SlotIndex::from_word(slot)) {
                return Some((atom, val));
            }
        }
        None
    }

    fn next_after_string_key(&mut self, target: Value, key: Value) -> Result<Next, JsError> {
        let Some(atom) = self.lookup_string_atom(key) else {
            return Err(invalid_key());
        };
        if let Some(next) = self.next_from_shape_or_deleted(target, atom) {
            return Ok(next);
        }
        Err(invalid_key())
    }

    pub(in crate::vm::meta_hooks) fn delete_typed_slot(
        &mut self,
        holder: Value,
        key: Atom,
        slot: SlotIndex,
    ) {
        self.atom.meta_hooks.last_deleted_named = Some(crate::vm::meta_hooks::DeletedName {
            holder,
            key,
            successor: self.indexed_successor(holder, key),
        });
        self.delete_shape_slot(holder, slot, PropertyKey::string(key));
    }

    /// Iteration already built the index. A deletion outside iteration should
    /// never build one just to remember a cursor.
    fn indexed_successor(&self, holder: Value, atom: Atom) -> Option<Atom> {
        let shape = self.object_data(holder)?.shape();
        let index = self.shapes[shape.index()].lookup_index.get()?;
        let pos = index.entry_position(PropertyKey::string(atom))?;
        index.entries[pos + 1..]
            .iter()
            .find_map(|&(key, slot)| match key {
                PropertyKey::String(next) if slot != crate::vm::shape_lookup::VACANT_SLOT => {
                    Some(next)
                }
                _ => None,
            })
    }

    fn next_from_shape_or_deleted(&mut self, target: Value, atom: Atom) -> Option<Next> {
        let shape = self.object_data(target)?.shape();
        let pos = self
            .shape_lookup_index(shape)
            .entry_position(PropertyKey::string(atom));
        if let Some(pos) = pos {
            return Some(self.next_from_shape_start(target, shape, pos + 1));
        }
        let cursor = self
            .atom
            .meta_hooks
            .last_deleted_named
            .filter(|cursor| cursor.holder == target && cursor.key == atom);
        if let Some(next) = cursor.and_then(|cursor| cursor.successor)
            && let Some(start) = self
                .shape_lookup_index(shape)
                .entry_position(PropertyKey::string(next))
        {
            return Some(self.next_from_shape_start(target, shape, start));
        }
        self.next_after_deleted_shape_atom(target, atom)
            .or_else(|| cursor.map(|_| self.first_map_entry(target)))
    }

    fn next_after_deleted_shape_atom(&mut self, target: Value, atom: Atom) -> Option<Next> {
        let mut cursor = Some(self.object_data(target)?.shape());
        let key = PropertyKey::string(atom);
        let mut live_after = Vec::new();
        while let Some(id) = cursor {
            let shape = &self.shapes[id.index()];
            match shape.transition {
                ShapeTransition::Add { key: candidate, .. } if candidate == key => {
                    for (next_atom, next_slot) in live_after.into_iter().rev() {
                        if let Some(val) = self.live_entry(target, next_atom, next_slot) {
                            return Some(Some((self.atom_string(next_atom), val)));
                        }
                    }
                    return Some(self.first_map_entry(target));
                }
                ShapeTransition::Add {
                    key: PropertyKey::String(next_atom),
                    slot,
                    ..
                } if !self.is_internal_property_name(next_atom) => {
                    live_after.push((next_atom, SlotIndex::from_word(slot)));
                }
                _ => {}
            }
            cursor = shape.parent();
        }
        None
    }

    fn next_after_map_key(&mut self, target: Value, key: Value) -> Result<Next, JsError> {
        let Some(norm) = self.normalize_table_key(key) else {
            return Err(invalid_key());
        };
        if self.object_data(target).is_none() {
            return Err(invalid_key());
        }
        self.heap
            .object_value_key_next(target, norm)
            .unwrap_or(Err(()))
            .map(|entry| entry.map(ready_entry))
            .map_err(|()| invalid_key())
    }
}
