//! Map natives of the collection dispatch: the entry writes and walks a Map native runs, and the
//! get-or-insert methods.

use super::*;

impl Vm {
    pub(super) fn map_delete(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(index) = self.map_entry_index(this, key) else {
            return Ok(Value::FALSE);
        };
        let removed = self
            .heap
            .with_map_entries_mut(this, |entries| entries.remove(index));
        let Some(removed) = removed else {
            return Err(self.incompatible_receiver(p, "Map method"));
        };
        if let Some(compaction) = removed {
            self.heap
                .move_collection_iterators(this, |slot| compaction.new_slot(slot));
        }
        Ok(Value::TRUE)
    }

    pub(super) fn map_clear(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        self.heap
            .with_map_entries_mut(this, |entries| entries.clear())
            .ok_or_else(|| self.incompatible_receiver(p, "Map method"))?;
        self.heap.move_collection_iterators(this, |_| 0);
        Ok(Value::UNDEFINED)
    }

    /// The iterator of a Map's keys, values or entries, after the brand check.
    pub(super) fn map_iterator(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        kind: IteratorKind,
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        self.collection_iterator(this, kind)
    }

    pub(super) fn map_for_each(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.type_error(p, "Map.prototype.forEach callback is not callable".into()));
        }
        let this_arg = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.with_prepared_callback(callback, this_arg, |vm, prepared| {
            vm.walk_collection(this, |vm, key, value| {
                let value = value.unwrap_or(Value::UNDEFINED);
                vm.call_prepared(p, prepared, &[value, key, this])?;
                Ok(true)
            })
        })?;
        Ok(Value::UNDEFINED)
    }

    /// `Map.prototype.getOrInsert`: the value of `key`, inserting `args[1]` when it is absent.
    pub(super) fn map_get_or_insert(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let key_hash = self.same_value_zero_hash(key);
        if let Some(found) = self.map_value_of(this, key, key_hash) {
            return Ok(found);
        }
        // Nothing ran since the miss above, so the key is still absent and this inserts
        // without probing again.
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.push_map_entry(this, key, key_hash, value);
        Ok(value)
    }

    /// `Map.prototype.getOrInsertComputed`: the value of `key`, or the result of `args[1]` on
    /// `key` inserted when it is absent.
    pub(super) fn map_get_or_insert_computed(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let callback = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.type_error(
                p,
                "Map.prototype.getOrInsertComputed callback is not callable".into(),
            ));
        }
        let key_hash = self.same_value_zero_hash(key);
        if let Some(found) = self.map_value_of(this, key, key_hash) {
            return Ok(found);
        }
        let canonical_key = canonicalize_keyed_collection_key(key);
        let computed = self.call_value(p, callback, Value::UNDEFINED, &[canonical_key])?;
        // The callback may have inserted the key: only then is the miss stale.
        if !self.overwrite_present_map_value(this, key, key_hash, computed) {
            self.push_map_entry(this, key, key_hash, computed);
        }
        Ok(computed)
    }

    /// The value of the entry `key` of the Map `this`, whose hash of `key` is `key_hash`.
    pub(super) fn map_value_of(&self, this: Value, key: Value, key_hash: u64) -> Option<Value> {
        let index = self.map_entry_index_hashed(this, key, key_hash)?;
        self.heap
            .map_entries(this)
            .map(|entries| entries.value_at(index))
    }

    /// Overwrites the value of `key` when the key is present now, returning whether it was.
    pub(super) fn overwrite_present_map_value(
        &mut self,
        this: Value,
        key: Value,
        key_hash: u64,
        value: Value,
    ) -> bool {
        let Some(index) = self.map_entry_index_hashed(this, key, key_hash) else {
            return false;
        };
        self.heap
            .with_map_entries_mut(this, |entries| entries.set_value(index, value));
        true
    }

    /// Appends the entry `key` → `value` to the Map `this`, whose hash of `key` is `key_hash`.
    pub(super) fn push_map_entry(&mut self, this: Value, key: Value, key_hash: u64, value: Value) {
        self.heap
            .with_map_entries_mut(this, |entries| entries.push((key, value), key_hash));
    }
}
