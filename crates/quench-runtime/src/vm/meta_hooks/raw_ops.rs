//! Raw value-keyed table reads, writes, deletions, and stateless next-entry iteration.

use super::super::property_key::PropertyKey;
use super::super::*;
use crate::bytecode::{KeyClass, KeyRule, KeyType};
use crate::heap::{NormalizedKey, normalize_value_key};

const MAX_DENSE_GAP: usize = 16;

impl Vm {
    /// Converts a non-string key into a 1-based dense slot index when applicable.
    #[inline]
    pub(in crate::vm) fn value_to_one_based_slot(&self, key: Value) -> Option<usize> {
        let one_based = self.as_exact_int64_direct(key).or_else(|| {
            let number = key.as_number()?;
            (number >= 1.0 && number.fract() == 0.0 && number <= i64::MAX as f64)
                .then_some(number as i64)
        })?;
        (one_based >= 1).then(|| (one_based - 1) as usize)
    }

    #[inline]
    pub(in crate::vm) fn as_exact_int64_direct(&self, value: Value) -> Option<i64> {
        if let Some(small) = value.as_int() {
            return Some(i64::from(small));
        }
        match self.heap.get(value) {
            Some(Cell::ExactInt64(n)) => Some(*n),
            _ => None,
        }
    }

    #[inline]
    pub(in crate::vm) fn normalize_table_key(&self, key: Value) -> Option<NormalizedKey> {
        normalize_value_key(key, self.as_exact_int64_direct(key))
    }

    /// Reads a typed-value non-string key (`ValueKeyMap` or dense element) in-lane without invoking guest hooks.
    pub fn try_typed_index_get_in_lane(&self, object: Value, key: Value) -> Option<Value> {
        if key.is_undefined() || key.is_deleted() || self.heap.is_string(key) {
            return None;
        }
        let data = self.object_data(object)?;
        if let Some(val) = self.raw_get_dense_element(object, key) {
            return Some(val);
        }
        let norm = self.normalize_table_key(key)?;
        if let Some(val) = data.value_key_get(norm) {
            return Some(val);
        }
        (!data.has_meta_descriptor() && data.proto().is_null()).then_some(Value::UNDEFINED)
    }

    /// Writes a typed-value non-string key (`ValueKeyMap` or dense element) in-lane when `__newindex` cannot intercept.
    pub fn try_typed_index_set_in_lane(
        &mut self,
        object: Value,
        key: Value,
        value: Value,
    ) -> bool {
        if key.is_undefined()
            || key.is_deleted()
            || self.heap.is_string(key)
            || key.as_number().is_some_and(f64::is_nan)
        {
            return false;
        }
        let Some(data) = self.object_data(object) else {
            return false;
        };
        if data.has_meta_descriptor() && self.atom.meta_hooks.newindex_installed {
            return false;
        }
        let Some(norm) = self.normalize_table_key(key) else {
            return false;
        };
        if self.try_raw_set_dense(object, norm, key, value) {
            return true;
        }
        self.raw_set_value_key_map(object, norm, key, value);
        true
    }

    /// The type of a table key (`KeyType`): `nil` or a deleted hole, a string, or any other value.
    fn key_type(&self, key: Value) -> KeyType {
        if key.is_undefined() || key.is_deleted() {
            KeyType::Absent
        } else if self.heap.is_string(key) {
            KeyType::String
        } else {
            KeyType::Value
        }
    }

    /// Where `key` goes in a table: its class under typed-value keys (`KeyRule::classify`).
    fn typed_key(&self, key: Value) -> KeyClass {
        KeyRule::TypedValue.classify(self.key_type(key))
    }

    /// Reads an own key directly from `target` without invoking metadata hooks or prototype lookup.
    pub(crate) fn raw_get_value(&self, target: Value, key: Value) -> Value {
        match self.typed_key(key) {
            KeyClass::Named => return self.raw_get_string(target, key).unwrap_or(Value::UNDEFINED),
            KeyClass::Valued => {}
            KeyClass::Absent | KeyClass::Coerced => return Value::UNDEFINED,
        }
        if let Some(val) = self.raw_get_dense_element(target, key) {
            return val;
        }
        let Some(norm) = self.normalize_table_key(key) else {
            return Value::UNDEFINED;
        };
        self.object_data(target)
            .and_then(|data| data.value_key_get(norm))
            .unwrap_or(Value::UNDEFINED)
    }

    fn raw_get_dense_element(&self, target: Value, key: Value) -> Option<Value> {
        let array = self.heap.array(target)?;
        let slot = if array.is_one_based() {
            self.value_to_one_based_slot(key)?
        } else {
            key.as_int().and_then(|n| usize::try_from(n).ok())?
        };
        array.element_at(slot).filter(|v| !v.is_deleted())
    }

    pub(in crate::vm) fn raw_get_string(&self, target: Value, key: Value) -> Option<Value> {
        let atom = self.lookup_string_atom(key)?;
        let data = self.object_data(target)?;
        let slot = self.property_shape_slot(data.shape(), PropertyKey::string(atom))?;
        self.slot_data_value(data, slot)
    }

    /// Sets or deletes `key` directly on `target` without metadata hook interception.
    pub(crate) fn raw_set_value(
        &mut self,
        p: Option<&ResidualProgram>,
        target: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        self.validate_table_key(p, key)?;
        if self.typed_key(key) == KeyClass::Named {
            self.raw_set_string(target, key, value);
            return Ok(());
        }
        let norm = self
            .normalize_table_key(key)
            .expect("validated non-string key");
        if self.try_raw_set_dense(target, norm, key, value) {
            return Ok(());
        }
        self.raw_set_value_key_map(target, norm, key, value);
        Ok(())
    }

    /// A value-keyed read of a table without a metatable, which `typed_index_read` answers as
    /// the raw read (no `Index` hook can claim an absent key); `None` for any other receiver.
    pub fn typed_read_without_meta(&self, object: Value, key: Value) -> Option<Value> {
        self.object_data(object)
            .is_some_and(|data| !data.has_meta_descriptor())
            .then(|| self.raw_get_value(object, key))
    }

    /// A value-keyed store of a table without a metatable, which `typed_index_write` makes as a
    /// raw store (no `NewIndex` hook can claim it): `false` for a key the store would refuse
    /// (`validate_table_key`) and for any other receiver, which the general write takes.
    pub fn typed_store_without_meta(&mut self, object: Value, key: Value, value: Value) -> bool {
        let refused = key.is_undefined()
            || key.is_deleted()
            || key.as_number().is_some_and(f64::is_nan);
        !refused
            && self
                .object_data(object)
                .is_some_and(|data| !data.has_meta_descriptor())
            && self.raw_set_value(None, object, key, value).is_ok()
    }

    fn validate_table_key(&mut self, p: Option<&ResidualProgram>, key: Value) -> Result<(), JsError> {
        let message = if key.is_undefined() || key.is_deleted() {
            Some("table index is undefined")
        } else if key.as_number().is_some_and(f64::is_nan) {
            Some("table index is NaN")
        } else {
            None
        };
        let Some(message) = message else {
            return Ok(());
        };
        Err(match p {
            Some(program) => self.type_error(program, message.into()),
            None => JsError(message.into()),
        })
    }

    pub(in crate::vm) fn raw_set_string(&mut self, target: Value, key: Value, value: Value) {
        let text = self.heap.string(key).expect("checked string").clone();
        let atom = self.intern_js_atom(&text);
        let prop_key = PropertyKey::string(atom);
        self.note_meta_descriptor_write(target, prop_key);
        if value.is_undefined() {
            self.delete_typed_named_property(target, atom);
            return;
        }
        let existing = self
            .object_data(target)
            .and_then(|data| self.property_shape_slot(data.shape(), prop_key));
        if let Some(slot) = existing {
            self.write_shape_slot(target, prop_key, slot, value);
        } else {
            let _ = self.create_shape_data_property(
                target,
                prop_key,
                value,
                super::super::DEFAULT_DATA_ATTRIBUTES,
            );
        }
    }

    fn raw_dense_set_slot(
        &self,
        target: Value,
        norm: NormalizedKey,
        key: Value,
    ) -> Option<(bool, usize, usize, bool, bool)> {
        let array = self.heap.array(target)?;
        let one_based = array.is_one_based();
        let slot = if one_based {
            self.value_to_one_based_slot(key)?
        } else {
            key.as_int().and_then(|n| usize::try_from(n).ok())?
        };
        let has_value_keys = array.has_value_keys();
        let in_map = has_value_keys && array.value_key_get(norm).is_some();
        Some((one_based, slot, array.element_len(), has_value_keys, in_map))
    }

    fn try_raw_set_dense(
        &mut self,
        target: Value,
        norm: NormalizedKey,
        key: Value,
        value: Value,
    ) -> bool {
        let Some((one_based, slot, dense_len, has_value_keys, in_map)) =
            self.raw_dense_set_slot(target, norm, key)
        else {
            return false;
        };
        let index = slot + usize::from(one_based);
        if slot < dense_len {
            if has_value_keys {
                self.raw_set_value_key_map(target, norm, key, Value::UNDEFINED);
            }
            let stored = if one_based && value.is_undefined() {
                Value::DELETED
            } else {
                value
            };
            self.store_validated_array_element(target, index, stored);
            return true;
        }
        if value.is_undefined() && one_based {
            self.raw_set_value_key_map(target, norm, key, value);
            return true;
        }
        if !in_map && slot <= dense_len.saturating_add(MAX_DENSE_GAP) {
            self.store_validated_array_element(target, index, value);
            return true;
        }
        false
    }

    fn raw_set_value_key_map(
        &mut self,
        target: Value,
        norm: NormalizedKey,
        key: Value,
        value: Value,
    ) {
        let needs_map = !value.is_undefined()
            || self
                .object_data(target)
                .is_some_and(Object::has_value_keys);
        if needs_map {
            if !value.is_undefined() && !value.is_deleted() && (key.is_heap() || value.is_heap()) {
                self.heap.write_barrier(target);
            }
            if let Some(data) = self.object_data_mut(target) {
                data.value_key_set(norm, key, value);
            }
        }
    }

    /// Returns the next live `(key, value)` pair of `target` after `key`.
    pub(crate) fn next_raw_entry(
        &mut self,
        p: Option<&ResidualProgram>,
        target: Value,
        key: Value,
    ) -> Result<Option<(Value, Value)>, JsError> {
        if self.object_data(target).is_none() {
            return Err(self.next_error(p, "bad argument #1 to 'next' (table expected)"));
        }
        if key.is_undefined() || key.is_deleted() {
            return Ok(self.next_from_dense(target, 0));
        }
        if let Some(slot) = self.next_dense_slot(target, key) {
            return Ok(self.next_from_dense(target, slot + 1));
        }
        if self.heap.is_string(key) {
            return self.next_after_string_key(p, target, key);
        }
        self.next_after_map_key(p, target, key)
    }

    fn next_dense_slot(&self, target: Value, key: Value) -> Option<usize> {
        let slot = self.value_to_one_based_slot(key)?;
        let norm = self.normalize_table_key(key)?;
        let array = self.heap.array(target)?;
        (array.is_one_based()
            && slot < array.element_len()
            && (!array.has_value_keys() || array.value_key_get(norm).is_none()))
        .then_some(slot)
    }

    fn next_error(&mut self, p: Option<&ResidualProgram>, message: &str) -> JsError {
        match p {
            Some(program) => self.type_error(program, message.into()),
            None => JsError(message.into()),
        }
    }

    fn next_from_dense(&mut self, target: Value, start_slot: usize) -> Option<(Value, Value)> {
        if let Some(array) = self.heap.array(target)
            && array.is_one_based()
        {
            let dense_len = array.element_len();
            for slot in start_slot..dense_len {
                if let Some(val) = array.element_at(slot).filter(|v| !v.is_deleted()) {
                    let key_val = self.exact_int64((slot + 1) as i64);
                    return Some((key_val, val));
                }
            }
        }
        self.next_from_shape(target, None)
    }

    fn next_from_shape(&mut self, target: Value, after: Option<Atom>) -> Option<(Value, Value)> {
        let shape = self.object_data(target)?.shape();
        let start = match after {
            Some(atom) => {
                self.shape_lookup_index(shape)
                    .entry_position(PropertyKey::string(atom))?
                    + 1
            }
            None => 0,
        };
        self.next_from_shape_start(target, shape, start)
    }

    fn next_from_shape_start(
        &mut self,
        target: Value,
        shape: u32,
        start: usize,
    ) -> Option<(Value, Value)> {
        if let Some((atom, val)) = self.next_live_shape_entry(target, shape, start) {
            return Some((self.atom_string(atom), val));
        }
        self.object_data(target).and_then(Object::value_key_first)
    }

    fn next_live_shape_entry(
        &self,
        target: Value,
        shape: u32,
        start: usize,
    ) -> Option<(Atom, Value)> {
        let data = self.object_data(target)?;
        let entries = &self.shape_lookup_index(shape).entries;
        for &(prop_key, slot) in entries.get(start..)? {
            let PropertyKey::String(atom) = prop_key else {
                continue;
            };
            if slot == super::super::shape_lookup::VACANT_SLOT
                || self.is_internal_property_name(atom)
            {
                continue;
            }
            if let Some(val) = self
                .slot_data_value(data, slot as usize)
                .filter(|v| !v.is_undefined())
            {
                return Some((atom, val));
            }
        }
        None
    }

    fn next_after_string_key(
        &mut self,
        p: Option<&ResidualProgram>,
        target: Value,
        key: Value,
    ) -> Result<Option<(Value, Value)>, JsError> {
        let Some(atom) = self.lookup_string_atom(key) else {
            return Err(self.next_error(p, "invalid key to 'next'"));
        };
        if let Some(next) = self.next_from_shape_or_deleted(target, atom) {
            return Ok(next);
        }
        Err(self.next_error(p, "invalid key to 'next'"))
    }

    fn next_from_shape_or_deleted(
        &mut self,
        target: Value,
        atom: Atom,
    ) -> Option<Option<(Value, Value)>> {
        let shape = self.object_data(target)?.shape();
        let pos = self
            .shape_lookup_index(shape)
            .entry_position(PropertyKey::string(atom));
        if let Some(pos) = pos {
            return Some(self.next_from_shape_start(target, shape, pos + 1));
        }
        if let Some(rest) = self.next_after_deleted_shape_atom(target, atom) {
            return Some(rest);
        }
        (self.atom.meta_hooks.last_deleted_named == Some((target, atom)))
            .then(|| self.object_data(target).and_then(Object::value_key_first))
    }

    fn next_after_deleted_shape_atom(
        &mut self,
        target: Value,
        atom: Atom,
    ) -> Option<Option<(Value, Value)>> {
        let mut cursor = Some(self.object_data(target)?.shape());
        let key = PropertyKey::string(atom);
        let mut live_after = Vec::new();
        while let Some(id) = cursor {
            let shape = &self.shapes[id as usize];
            match shape.transition {
                ShapeTransition::Add {
                    key: candidate, ..
                } if candidate == key => {
                    for (next_atom, next_slot) in live_after.into_iter().rev() {
                        let val = self
                            .object_data(target)
                            .and_then(|d| self.slot_data_value(d, next_slot));
                        if let Some(val) = val.filter(|v| !v.is_undefined()) {
                            return Some(Some((self.atom_string(next_atom), val)));
                        }
                    }
                    return Some(self.object_data(target).and_then(Object::value_key_first));
                }
                ShapeTransition::Add {
                    key: PropertyKey::String(next_atom),
                    slot,
                    ..
                } if !self.is_internal_property_name(next_atom) => {
                    live_after.push((next_atom, slot as usize));
                }
                _ => {}
            }
            cursor = shape.parent();
        }
        None
    }

    fn next_after_map_key(
        &mut self,
        p: Option<&ResidualProgram>,
        target: Value,
        key: Value,
    ) -> Result<Option<(Value, Value)>, JsError> {
        let Some(norm) = self.normalize_table_key(key) else {
            return Err(self.next_error(p, "invalid key to 'next'"));
        };
        let Some(data) = self.object_data(target) else {
            return Err(self.next_error(p, "invalid key to 'next'"));
        };
        data.value_key_next(norm)
            .map_err(|()| self.next_error(p, "invalid key to 'next'"))
    }
}
