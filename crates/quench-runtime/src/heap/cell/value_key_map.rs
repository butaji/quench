//! Value-keyed property storage for general keys (`ValueKeyMap`): integers outside dense
//! array slots, non-integral floats (with `-0.0 == 0` and exact int/float unification),
//! booleans, functions, objects, and arrays. Strings use `Atom` properties; `undefined`/`NaN` are rejected.

use crate::Value;
use rustc_hash::FxHashMap;

const INDEX_PROMOTE_THRESHOLD: usize = 16;

/// Canonical lookup key preserving typed-value equality (`3 == 3.0`, `-0.0 == 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NormalizedKey {
    Int(i64),
    FloatBits(u64),
    Bits(u64),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueKeyEntry {
    pub(crate) norm: NormalizedKey,
    pub(crate) key: Value,
    pub(crate) value: Value,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ValueKeyMap {
    entries: Vec<ValueKeyEntry>,
    index: Option<FxHashMap<NormalizedKey, usize>>,
    live: usize,
}

/// Normalizes a non-string key; returns `None` for `undefined`/`deleted`/`NaN`.
#[inline]
pub(crate) fn normalize_value_key(key: Value, exact_int64: Option<i64>) -> Option<NormalizedKey> {
    if key.is_undefined() || key.is_deleted() {
        return None;
    }
    if let Some(small) = key.as_int() {
        return Some(NormalizedKey::Int(i64::from(small)));
    }
    if let Some(exact) = exact_int64 {
        return Some(NormalizedKey::Int(exact));
    }
    if let Some(float) = key.as_number() {
        if float.is_nan() {
            return None;
        }
        if let Some(exact) = crate::vm::exact_int::float_to_exact_int64(float) {
            return Some(NormalizedKey::Int(exact));
        }
        if float == 0.0 {
            return Some(NormalizedKey::Int(0));
        }
        return Some(NormalizedKey::FloatBits(float.to_bits()));
    }
    Some(NormalizedKey::Bits(key.to_bits()))
}

impl ValueKeyMap {
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.live == 0
    }

    #[inline]
    fn find_slot(&self, norm: NormalizedKey) -> Option<usize> {
        let slot = self.find_slot_including_tombstone(norm)?;
        (!self.entries[slot].value.is_deleted()).then_some(slot)
    }

    #[inline]
    fn find_slot_including_tombstone(&self, norm: NormalizedKey) -> Option<usize> {
        if let Some(ref index) = self.index {
            return index.get(&norm).copied();
        }
        self.entries.iter().position(|entry| entry.norm == norm)
    }

    #[inline]
    pub(crate) fn get(&self, norm: NormalizedKey) -> Option<Value> {
        let slot = self.find_slot(norm)?;
        Some(self.entries[slot].value)
    }

    pub(crate) fn set(&mut self, norm: NormalizedKey, key: Value, value: Value) {
        if value.is_undefined() || value.is_deleted() {
            self.remove(norm);
            return;
        }
        if let Some(slot) = self.find_slot_including_tombstone(norm) {
            if self.entries[slot].value.is_deleted() {
                self.live += 1;
                self.entries[slot].key = key;
            }
            self.entries[slot].value = value;
            return;
        }
        let slot = self.entries.len();
        self.entries.push(ValueKeyEntry { norm, key, value });
        self.live += 1;
        if let Some(ref mut index) = self.index {
            index.insert(norm, slot);
        } else if self.entries.len() > INDEX_PROMOTE_THRESHOLD {
            self.promote_index();
        }
    }

    pub(crate) fn remove(&mut self, norm: NormalizedKey) -> bool {
        let Some(slot) = self.find_slot(norm) else {
            return false;
        };
        self.entries[slot].key = Value::DELETED;
        self.entries[slot].value = Value::DELETED;
        self.live -= 1;
        true
    }

    fn promote_index(&mut self) {
        let mut map = FxHashMap::with_capacity_and_hasher(self.entries.len(), Default::default());
        for (slot, entry) in self.entries.iter().enumerate() {
            map.insert(entry.norm, slot);
        }
        self.index = Some(map);
    }

    pub(crate) fn first_live(&self) -> Option<(Value, Value)> {
        self.scan_from(0)
    }

    /// Returns the next live entry after `norm`, allowing deleted-tombstone keys during traversal.
    pub(crate) fn next_after(&self, norm: NormalizedKey) -> Result<Option<(Value, Value)>, ()> {
        let Some(slot) = self.find_slot_including_tombstone(norm) else {
            return Err(());
        };
        Ok(self.scan_from(slot + 1))
    }

    fn scan_from(&self, start: usize) -> Option<(Value, Value)> {
        self.entries
            .get(start..)?
            .iter()
            .find(|entry| !entry.value.is_deleted())
            .map(|entry| (entry.key, entry.value))
    }

    pub(crate) fn visit_roots(&self, mut visit: impl FnMut(Value)) {
        for entry in &self.entries {
            if !entry.value.is_deleted() {
                visit(entry.key);
                visit(entry.value);
            }
        }
    }

    pub(crate) fn allocated_bytes(&self) -> usize {
        self.entries.capacity() * std::mem::size_of::<ValueKeyEntry>()
            + self.index.as_ref().map_or(0, |index| {
                index.capacity()
                    * (std::mem::size_of::<NormalizedKey>() + std::mem::size_of::<usize>() + 1)
            })
    }
}
