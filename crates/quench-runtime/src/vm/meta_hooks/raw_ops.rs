//! Raw value-keyed table reads, writes, deletions, and stateless next-entry iteration.

use super::super::property_key::PropertyKey;
use super::super::*;
use crate::bytecode::{KeyClass, KeyRule, KeyType};
use crate::heap::{NormalizedKey, normalize_value_key};

mod iteration;
mod rehash;

const MAX_DENSE_GAP: usize = 16;

struct DenseSetTarget {
    is_array: bool,
    one_based: bool,
    init_one_based: bool,
    slot: usize,
    dense_len: usize,
    in_map: bool,
}

enum OwnRead {
    Ready(Value),
    Pending(PropertyKey),
}

impl OwnRead {
    fn ready(self) -> Option<Value> {
        match self {
            Self::Ready(value) => Some(value),
            Self::Pending(_) => None,
        }
    }
}

impl Vm {
    /// Converts a non-string key into a 1-based dense slot index when applicable.
    #[inline]
    pub(in crate::vm) fn value_to_one_based_slot(&self, key: Value) -> Option<usize> {
        let one_based = self.as_exact_int64(key).or_else(|| {
            let number = key.as_number()?;
            (number >= 1.0 && number.fract() == 0.0 && number <= i64::MAX as f64)
                .then_some(number as i64)
        })?;
        (one_based >= 1).then(|| (one_based - 1) as usize)
    }

    #[inline]
    pub(in crate::vm) fn normalize_table_key(&self, key: Value) -> Option<NormalizedKey> {
        normalize_value_key(key, self.as_exact_int64(key))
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

    /// A read with no guest effects. Only a pending host member needs a
    /// continuation. An actual miss is a completed read of undefined.
    fn probe_raw_value(&self, target: Value, key: Value) -> OwnRead {
        match self.typed_key(key) {
            KeyClass::Named => {
                let Some(atom) = self.lookup_string_atom(key) else {
                    return OwnRead::Ready(Value::UNDEFINED);
                };
                let name = PropertyKey::string(atom);
                self.classify_own_data(target, name, self.raw_named_value(target, name))
            }
            KeyClass::Valued => OwnRead::Ready(self.raw_value_key(target, key)),
            KeyClass::Absent | KeyClass::Coerced => OwnRead::Ready(Value::UNDEFINED),
        }
    }

    fn classify_own_data(&self, target: Value, name: PropertyKey, value: Value) -> OwnRead {
        if value.is_undefined() && self.is_pending_lazy_data_property(target, name) {
            OwnRead::Pending(name)
        } else {
            OwnRead::Ready(value)
        }
    }

    /// Internal storage inspection never calls a host initializer.
    pub(crate) fn raw_get_value(&self, target: Value, key: Value) -> Value {
        self.probe_raw_value(target, key).ready().unwrap_or(Value::UNDEFINED)
    }

    /// Observe own data without invoking a metadata hook. Materialization
    /// can change the shape, so retain the key and never a pre-call slot.
    pub(crate) fn read_own_value(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        self.finish_own_read(p, target, self.probe_raw_value(target, key))
    }

    fn finish_own_read(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        read: OwnRead,
    ) -> Result<Value, JsError> {
        match read {
            OwnRead::Ready(value) => Ok(value),
            OwnRead::Pending(name) => {
                self.materialize_lazy_data_property(p, target, name)?;
                Ok(self.raw_named_value(target, name))
            }
        }
    }

    fn raw_value_key(&self, target: Value, key: Value) -> Value {
        if let Some(val) = self.raw_get_dense_element(target, key) {
            return val;
        }
        let Some(norm) = self.normalize_table_key(key) else {
            return Value::UNDEFINED;
        };
        self.object_data(target)
            .and_then(|_| self.heap.object_value_key_get(target, norm))
            .unwrap_or(Value::UNDEFINED)
    }

    fn dense_slot_for_key(&self, key: Value, one_based: bool) -> Option<usize> {
        if one_based {
            self.value_to_one_based_slot(key)
        } else {
            key.as_int().and_then(|n| usize::try_from(n).ok())
        }
    }

    fn raw_get_dense_element(&self, target: Value, key: Value) -> Option<Value> {
        let object = self.heap.object(target)?;
        let is_array = object.is_array();
        let one_based = object.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena);
        if !is_array && !one_based {
            return None;
        }
        let slot = self.dense_slot_for_key(key, one_based)?;
        object
            .element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena)
            .filter(|v| !v.is_deleted())
    }

    fn raw_named_value(&self, target: Value, name: PropertyKey) -> Value {
        self.object_data(target)
            .and_then(|data| {
                let slot = self.property_shape_slot(data.shape(), name)?;
                self.slot_data_value(data, slot)
            })
            .unwrap_or(Value::UNDEFINED)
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
            return self.raw_set_string(target, key, value);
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
            .is_some_and(|data| !self.has_metatable(data))
            .then(|| self.probe_raw_value(object, key).ready())?
    }

    /// A value-keyed store of a table without a metatable, which `typed_index_write` makes as a
    /// raw store (no `NewIndex` hook can claim it): `false` for a key the store would refuse
    /// (`validate_table_key`) and for any other receiver, which the general write takes.
    pub fn typed_store_without_meta(&mut self, object: Value, key: Value, value: Value) -> bool {
        self.object_data(object)
            .is_some_and(|data| !self.has_metatable(data))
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

    fn raw_set_string(&mut self, target: Value, key: Value, value: Value) -> Result<(), JsError> {
        let atom = self.string_key_atom(key).expect("checked string");
        let prop_key = PropertyKey::string(atom);
        if value.is_undefined() {
            self.delete_typed_named_property(target, atom);
            return Ok(());
        }
        let Some(shape) = self.object_data(target).map(Object::shape) else {
            return Ok(());
        };
        let Some(slot) = self.property_shape_slot(shape, prop_key) else {
            return self
                .add_shape_data_slot(target, shape, prop_key, value, DEFAULT_DATA_ATTRIBUTES)
                .map(drop);
        };
        // Replacing the backing value alone would expose it as the getter.
        if self.is_pending_lazy_data_property(target, prop_key) {
            return self.replace_lazy_data_property(target, prop_key, value).map(drop);
        }
        self.write_shape_slot(target, prop_key, slot, value);
        Ok(())
    }

    fn raw_dense_set_target(
        &self,
        target: Value,
        norm: NormalizedKey,
        key: Value,
    ) -> Option<DenseSetTarget> {
        let object = self.heap.object(target)?;
        let is_array = object.is_array();
        let one_based = object.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena);
        let dense_len =
            object.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena);
        if !is_array && !one_based && dense_len != 0 {
            return None;
        }
        let init_one_based = !is_array && !one_based;
        let slot = self.dense_slot_for_key(key, one_based || init_one_based)?;
        let in_map = self.heap.object_has_value_keys(target)
            && self.heap.object_value_key_get(target, norm).is_some();
        Some(DenseSetTarget {
            is_array,
            one_based,
            init_one_based,
            slot,
            dense_len,
            in_map,
        })
    }

    fn try_raw_set_dense(
        &mut self,
        target: Value,
        norm: NormalizedKey,
        key: Value,
        value: Value,
    ) -> bool {
        let Some(dst) = self.raw_dense_set_target(target, norm, key) else {
            return false;
        };
        let use_one_based = dst.one_based || dst.init_one_based;
        if dst.slot < dst.dense_len {
            if dst.in_map {
                self.raw_set_value_key_map(target, norm, key, Value::UNDEFINED);
            }
            let index = dst.slot + usize::from(dst.one_based);
            self.store_validated_array_element(target, index, value);
            return true;
        }
        if dst.in_map
            || (use_one_based && value.is_undefined())
            || dst.slot > dst.dense_len.saturating_add(MAX_DENSE_GAP)
        {
            return false;
        }
        self.grow_raw_dense_element(target, dst, value);
        true
    }

    fn grow_raw_dense_element(&mut self, target: Value, dst: DenseSetTarget, value: Value) {
        if dst.slot > dst.dense_len
            && (dst.one_based || dst.init_one_based)
            && self.heap.object_has_value_keys(target)
        {
            self.heap.promote_one_based_from_map(target, dst.slot + 1);
        }
        if dst.is_array {
            let index = dst.slot + usize::from(dst.one_based);
            // A contiguous append establishes the same storage and prototype
            // proofs as the indexed store.
            if dst.slot != dst.dense_len || !self.append_dense_element(target, index, value) {
                self.store_validated_array_element(target, index, value);
            }
            return;
        }
        self.heap.grow_object_elements_with(target, value, |edge| {
            if dst.init_one_based {
                edge.ensure_one_based_elements();
            }
            if dst.slot == dst.dense_len {
                edge.push_element(value)
            } else {
                let grown = edge.resize_elements(dst.slot + 1, Value::DELETED);
                edge.write_element(dst.slot, value);
                grown
            }
        });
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
                .is_some_and(|object| object.has_value_keys(self.heap.extras_arena()));
        if !needs_map {
            return;
        }
        let Some(mut edge) = self.heap.object_mutation(target) else {
            return;
        };
        if edge.set_value_key(norm, key, value)
            && let NormalizedKey::Int(int_key) = norm
            && (1..=rehash::MAX_REHASH_ARRAY_LEN as i64).contains(&int_key)
        {
            self.try_rehash_dense_part(target);
        }
    }
}
