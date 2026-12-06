//! Map and Set builtins: entry index hashing.

use super::*;

impl Vm {
    /// The value of a Map `get` (`undefined` when absent), or the presence of `key` for a
    /// `has`; one hash of the key and one probe, whatever the lookup.
    #[inline(always)]
    pub fn pure_collection_lookup(
        &self,
        native: Native,
        receiver: Value,
        key: Value,
    ) -> Option<Value> {
        match native {
            Native::MapGet => {
                let entries = self.core.heap.map_entries(receiver)?;
                return Some(
                    self.collection_entry_index(entries, key, self.same_value_zero_hash(key))
                        .map_or(Value::UNDEFINED, |index| entries.value_at(index)),
                );
            }
            Native::MapHas => {
                return Some(self.has_key(self.core.heap.map_entries(receiver)?, key));
            }
            Native::SetHas => {
                return Some(self.has_key(self.core.heap.set_entries(receiver)?, key));
            }
            _ => {}
        }
        // A value that cannot be held weakly was never added: identity alone decides.
        match (native, self.core.heap.get(receiver)?) {
            (Native::WeakMapGet, Cell::WeakMap { entries, .. }) => {
                Some(entries.get(key).unwrap_or(Value::UNDEFINED))
            }
            (Native::WeakMapHas, Cell::WeakMap { entries, .. }) => {
                Some(Value::boolean(entries.contains(key)))
            }
            (Native::WeakSetHas, Cell::WeakSet { entries, .. }) => {
                Some(Value::boolean(entries.contains(key)))
            }
            _ => None,
        }
    }

    /// Whether `key` is an entry of the collection `entries` (`Map.prototype.has`,
    /// `Set.prototype.has`), by one hash and one probe.
    #[inline(always)]
    pub(super) fn has_key<T: crate::heap::CollectionEntry>(
        &self,
        entries: &crate::heap::CollectionEntries<T>,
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
    pub(in crate::vm) fn set_add(&mut self, set: Value, value: Value) -> bool {
        if !self.core.heap.is_set(set) {
            return false;
        }
        let value = canonical_collection_key(value);
        let value_hash = self.same_value_zero_hash(value);
        if self
            .set_entry_index_hashed(set, value, value_hash)
            .is_none()
        {
            self.core.heap.grow_collection_payload(set, |storage| {
                if let CollectionStorage::Set(entries) = storage {
                    entries.push(value, value_hash);
                }
            });
        }
        true
    }

    /// `Map.prototype.set` of `map` with its `args`, which runs no guest code: the key's
    /// entry takes the value, or a new entry is appended. `false`, with nothing written,
    /// when `map` is no Map.
    pub fn map_set(&mut self, map: Value, args: &[Value]) -> bool {
        let Some(entries) = self.core.heap.map_entries(map) else {
            return false;
        };
        // Map.prototype.set stores -0 as +0 (`canonical_collection_key`).
        let key = canonical_collection_key(args.first().copied().unwrap_or(Value::UNDEFINED));
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let key_hash = self.same_value_zero_hash(key);
        if let Some(index) = self.collection_entry_index(entries, key, key_hash) {
            // An existing entry takes the value: the payload does not grow.
            if let Some(entries) = self.core.heap.map_entries_mut(map) {
                entries.set_value(index, value);
            }
            return true;
        }
        self.core.heap.grow_collection_payload(map, |storage| {
            if let CollectionStorage::Map(entries) = storage {
                entries.push((key, value), key_hash);
            }
        });
        true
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
        let Some(entries) = self.core.heap.map_entries(map) else {
            return None;
        };
        self.collection_entry_index(entries, key, key_hash)
    }

    pub(super) fn set_entry_index_hashed(
        &self,
        set: Value,
        value: Value,
        key_hash: u64,
    ) -> Option<usize> {
        let Some(entries) = self.core.heap.set_entries(set) else {
            return None;
        };
        self.collection_entry_index(entries, value, key_hash)
    }

    /// The slot of the entry whose key is SameValueZero to `key`, whose hash is `key_hash`.
    /// Inlined into every lookup, so a Map or Set read is one probe with no call.
    #[inline(always)]
    pub(super) fn collection_entry_index<T: crate::heap::CollectionEntry>(
        &self,
        entries: &crate::heap::CollectionEntries<T>,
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
    #[inline(always)]
    pub(in crate::vm) fn same_value_zero_hash(&self, key: Value) -> u64 {
        crate::staged::collections::key_hash(&self.core.heap, key)
    }
}
