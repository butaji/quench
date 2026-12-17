//! A map from small dense ids (atoms, function and register indices) to values, kept as one flat
//! vector indexed by the id: a lookup is an index, never a hash or a tree walk. Iteration runs in
//! ascending id order, the order a `BTreeMap` over the same ids gives.

mod flat;

use std::marker::PhantomData;

pub use flat::{FlatMap, FlatSet};
pub use quench_edge::DenseKey;

/// A dense column can be extended, restored out of order, or rewritten.
/// Only a gap needs default values. The new cell is written exactly once.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn write_at<T: Default + Clone>(column: &mut Vec<T>, index: usize, value: T) {
    if let Some(existing) = column.get_mut(index) {
        *existing = value;
    } else {
        if column.len() < index {
            column.resize(index, T::default());
        }
        column.push(value);
    }
}

#[test]
fn dense_writes_preserve_neighbors_and_fill_only_gaps() {
    let mut column = Vec::new();
    for (at, value) in [(0, 7), (1, 9), (4, 2), (1, 8), (3, 4)] {
        write_at(&mut column, at, value);
    }
    assert_eq!(column, [7, 8, 0, 4, 2]);
}

/// Values by dense typed id (`K`); an id with no entry holds `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DenseMap<V, K: DenseKey = u32> {
    slots: Vec<Option<V>>,
    len: usize,
    key: PhantomData<fn() -> K>,
}

impl<V, K: DenseKey> Default for DenseMap<V, K> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            len: 0,
            key: PhantomData,
        }
    }
}

impl<V, K: DenseKey> DenseMap<V, K> {
    pub fn get(&self, id: &K) -> Option<&V> {
        self.slots.get(id.index())?.as_ref()
    }

    pub fn get_mut(&mut self, id: &K) -> Option<&mut V> {
        self.slots.get_mut(id.index())?.as_mut()
    }

    pub fn contains_key(&self, id: &K) -> bool {
        self.get(id).is_some()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn slot(&mut self, id: K) -> &mut Option<V> {
        let index = id.index();
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || None);
        }
        &mut self.slots[index]
    }

    /// Sets `id`'s value, returning the one it replaced.
    pub fn insert(&mut self, id: K, value: V) -> Option<V> {
        let previous = self.slot(id).replace(value);
        self.len += usize::from(previous.is_none());
        previous
    }

    pub fn remove(&mut self, id: &K) -> Option<V> {
        let removed = self.slots.get_mut(id.index())?.take();
        self.len -= usize::from(removed.is_some());
        removed
    }

    /// `id`'s value, made by `make` where it has none.
    pub fn get_or_insert_with(&mut self, id: K, make: impl FnOnce() -> V) -> &mut V {
        let len = &mut self.len;
        let index = id.index();
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || None);
        }
        self.slots[index].get_or_insert_with(|| {
            *len += 1;
            make()
        })
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.len = 0;
    }

    /// The slots the table holds room for, ids with no entry included.
    pub fn capacity(&self) -> usize {
        self.slots.capacity()
    }

    /// Keeps the entries `keep` accepts.
    pub fn retain(&mut self, mut keep: impl FnMut(K, &mut V) -> bool) {
        for (id, slot) in self.slots.iter_mut().enumerate() {
            if slot.as_mut().is_some_and(|value| !keep(K::from_index(id), value)) {
                *slot = None;
                self.len -= 1;
            }
        }
    }

    /// The entries, by ascending id.
    pub fn iter(&self) -> impl Iterator<Item = (K, &V)> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(id, slot)| Some((K::from_index(id), slot.as_ref()?)))
    }

    /// The entries mutably, by ascending id.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (K, &mut V)> + '_ {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(id, slot)| Some((K::from_index(id), slot.as_mut()?)))
    }

    /// The ids with an entry, ascending.
    pub fn keys(&self) -> impl Iterator<Item = K> + '_ {
        self.iter().map(|(id, _)| id)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> + '_ {
        self.iter().map(|(_, value)| value)
    }
}

impl<V: Default, K: DenseKey> DenseMap<V, K> {
    /// `id`'s value, its default where it has none.
    pub fn entry_or_default(&mut self, id: K) -> &mut V {
        self.get_or_insert_with(id, V::default)
    }
}

impl<V, K: DenseKey> FromIterator<(K, V)> for DenseMap<V, K> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let mut map = Self::default();
        for (id, value) in entries {
            map.insert(id, value);
        }
        map
    }
}

impl<V, K: DenseKey> std::ops::Index<&K> for DenseMap<V, K> {
    type Output = V;

    /// `id`'s value; an id with no entry panics, as a map's index does.
    fn index(&self, id: &K) -> &V {
        self.get(id).expect("the dense map holds the id")
    }
}

impl<V, K: DenseKey> IntoIterator for DenseMap<V, K> {
    type Item = (K, V);
    type IntoIter = std::iter::FilterMap<
        std::iter::Enumerate<std::vec::IntoIter<Option<V>>>,
        fn((usize, Option<V>)) -> Option<(K, V)>,
    >;

    /// The entries, by ascending id.
    fn into_iter(self) -> Self::IntoIter {
        self.slots
            .into_iter()
            .enumerate()
            .filter_map(occupied_slot::<K, V> as fn(_) -> _)
    }
}

/// An owned slot's entry, where it holds one.
fn occupied_slot<K: DenseKey, V>((id, slot): (usize, Option<V>)) -> Option<(K, V)> {
    Some((K::from_index(id), slot?))
}

/// The index in `values` of the first value `matches` accepts, pushing `make()` at the end when none does:
/// a table interned in first-seen order.
pub fn find_or_push<T>(
    values: &mut Vec<T>,
    matches: impl Fn(&T) -> bool,
    make: impl FnOnce() -> T,
) -> usize {
    match values.iter().position(matches) {
        Some(index) => index,
        None => {
            values.push(make());
            values.len() - 1
        }
    }
}
