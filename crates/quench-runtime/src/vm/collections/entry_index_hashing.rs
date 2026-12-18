//! Map and Set builtins: entry index hashing.

use super::*;

impl Vm {
    /// The answer of a lookup on `receiver` from its entries, `None` when the receiver does not
    /// hold the lookup's collection. One hash of the key and one probe, whatever the lookup.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn pure_collection_lookup(&self, native: Native, receiver: Value, key: Value) -> Option<Value> {
        self.pure_lookup_member(LookupNative::of(native)?, receiver, key)
    }

    /// The answer of a lookup member, as `pure_collection_lookup` gives it for its `Native`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn pure_lookup_member(
        &self,
        native: LookupNative,
        receiver: Value,
        key: Value,
    ) -> Option<Value> {
        match native {
            LookupNative::MapGet => {
                let entries = self.heap.map_entries(receiver)?;
                Some(
                    self.collection_entry_index(&entries, key, self.same_value_zero_hash(key))
                        .map_or(Value::UNDEFINED, |index| entries.value_at(index)),
                )
            }
            LookupNative::MapHas => Some(self.has_key(&self.heap.map_entries(receiver)?, key)),
            LookupNative::SetHas => Some(self.has_key(&self.heap.set_entries(receiver)?, key)),
            // A value that cannot be held weakly was never added: identity alone decides.
            LookupNative::WeakMapGet => {
                let Cell::WeakMap { entries, .. } = self.heap.get(receiver)? else {
                    return None;
                };
                Some(entries.get(key).unwrap_or(Value::UNDEFINED))
            }
            LookupNative::WeakMapHas => {
                let Cell::WeakMap { entries, .. } = self.heap.get(receiver)? else {
                    return None;
                };
                Some(Value::boolean(entries.contains(key)))
            }
            LookupNative::WeakSetHas => {
                let Cell::WeakSet { entries, .. } = self.heap.get(receiver)? else {
                    return None;
                };
                Some(Value::boolean(entries.contains(key)))
            }
        }
    }

    /// Whether `key` is an entry of the collection `entries` (`Map.prototype.has`,
    /// `Set.prototype.has`), by one hash and one probe.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn has_key<T: crate::heap::ArenaEntry>(
        &self,
        entries: &crate::heap::EntriesView<'_, T>,
        key: Value,
    ) -> Value {
        Value::boolean(
            self.collection_entry_index(entries, key, self.same_value_zero_hash(key))
                .is_some(),
        )
    }

    /// Set.prototype.add's effect on a Set; `false` for any other receiver. The value is
    /// canonicalized, then hashed once; a probe that finds it adds nothing, and a miss
    /// appends the entry.
    pub fn set_add(&mut self, set: Value, value: Value) -> bool {
        if !self.heap.is_set(set) {
            return false;
        }
        let value = canonical_collection_key(value);
        let value_hash = self.same_value_zero_hash(value);
        if self
            .set_entry_index_hashed(set, value, value_hash)
            .is_none()
        {
            self.heap
                .with_set_entries_mut(set, |entries| entries.push(value, value_hash));
        }
        true
    }

    /// `Map.prototype.set` of `map` with its `args`, which runs no guest code: the key's
    /// entry takes the value, or a new entry is appended. `false`, with nothing written,
    /// when `map` is no Map.
    pub fn map_set(&mut self, map: Value, args: &[Value]) -> bool {
        let Some(entries) = self.heap.map_entries(map) else {
            return false;
        };
        // Map.prototype.set stores -0 as +0 (`canonical_collection_key`).
        let key = canonical_collection_key(args.first().copied().unwrap_or(Value::UNDEFINED));
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let key_hash = self.same_value_zero_hash(key);
        if let Some(index) = self.collection_entry_index(&entries, key, key_hash) {
            // An existing entry takes the value: the payload does not grow.
            self.heap
                .with_map_entries_mut(map, |entries| entries.set_value(index, value));
            return true;
        }
        self.heap
            .with_map_entries_mut(map, |entries| entries.push((key, value), key_hash));
        true
    }

    /// `Map.prototype.delete` in place on a Map receiver: returns `None` when `map` is no Map,
    /// otherwise whether `key` was present and removed (with active iterators adjusted).
    pub fn map_delete_in_place(&mut self, map: Value, key: Value) -> Option<bool> {
        if !self.heap.is_map(map) {
            return None;
        }
        let Some(index) = self.map_entry_index(map, key) else {
            return Some(false);
        };
        let removed = self
            .heap
            .with_map_entries_mut(map, |entries| entries.remove(index))?;
        if let Some(compaction) = removed {
            self.heap
                .move_collection_iterators(map, |slot| compaction.new_slot(slot));
        }
        Some(true)
    }

    /// `Set.prototype.delete` in place on a Set receiver: returns `None` when `set` is no Set,
    /// otherwise whether `value` was present and removed (with active iterators adjusted).
    pub fn set_delete_in_place(&mut self, set: Value, value: Value) -> Option<bool> {
        if !self.heap.is_set(set) {
            return None;
        }
        let Some(index) = self.set_entry_index(set, value) else {
            return Some(false);
        };
        let removed = self
            .heap
            .with_set_entries_mut(set, |entries| entries.remove(index))?;
        if let Some(compaction) = removed {
            self.heap
                .move_collection_iterators(set, |slot| compaction.new_slot(slot));
        }
        Some(true)
    }

    pub(in crate::vm) fn map_entry_index(&self, map: Value, key: Value) -> Option<usize> {
        self.map_entry_index_hashed(map, key, self.same_value_zero_hash(key))
    }

    pub(in crate::vm) fn set_entry_index(&self, set: Value, value: Value) -> Option<usize> {
        self.set_entry_index_hashed(set, value, self.same_value_zero_hash(value))
    }

    pub(super) fn map_entry_index_hashed(
        &self,
        map: Value,
        key: Value,
        key_hash: u64,
    ) -> Option<usize> {
        let entries = self.heap.map_entries(map)?;
        self.collection_entry_index(&entries, key, key_hash)
    }

    pub(super) fn set_entry_index_hashed(
        &self,
        set: Value,
        value: Value,
        key_hash: u64,
    ) -> Option<usize> {
        let entries = self.heap.set_entries(set)?;
        self.collection_entry_index(&entries, value, key_hash)
    }

    /// The slot of the entry whose key is SameValueZero to `key`, whose hash is `key_hash`.
    /// Inlined into every lookup, so a Map or Set read is one probe with no call.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn collection_entry_index<T: crate::heap::ArenaEntry>(
        &self,
        entries: &crate::heap::EntriesView<'_, T>,
        key: Value,
        key_hash: u64,
    ) -> Option<usize> {
        crate::staged::collections::probe(entries, key, key_hash, |candidate| {
            self.same_value_zero(candidate, key)
        })
    }

    pub(in crate::vm) fn same_value_zero(&self, left: Value, right: Value) -> bool {
        self.strict_equal(left, right)
            || (left.as_number().is_some_and(f64::is_nan)
                && right.as_number().is_some_and(f64::is_nan))
    }

    /// The hash of `key` under which SameValueZero-equal keys agree (`staged::collections::key_hash`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn same_value_zero_hash(&self, key: Value) -> u64 {
        crate::staged::collections::key_hash(&self.heap, key)
    }
}
