//! A bitset indexed by a typed [`DenseKey`], preventing keys of different families from mixing.

use std::marker::PhantomData;

use quench_edge::DenseKey;

use super::BitSet;

/// A typed bitset whose elements share one `DenseKey` family.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypedBitSet<K: DenseKey> {
    bits: BitSet,
    key: PhantomData<fn() -> K>,
}

impl<K: DenseKey> TypedBitSet<K> {
    pub const EMPTY: Self = Self {
        bits: BitSet::EMPTY,
        key: PhantomData,
    };

    pub fn new(len: usize) -> Self {
        Self {
            bits: BitSet::new(len),
            key: PhantomData,
        }
    }

    pub fn len(&self) -> usize {
        self.bits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bits.is_empty()
    }

    pub fn contains(&self, key: K) -> bool {
        self.bits.contains(key.index())
    }

    pub fn insert(&mut self, key: K) -> bool {
        self.bits.insert(key.index())
    }

    pub fn checked_insert(&mut self, key: K) -> Option<bool> {
        self.bits.checked_insert(key.index())
    }

    pub fn insert_growing(&mut self, key: K) -> bool {
        self.bits.insert_growing(key.index())
    }

    pub fn remove(&mut self, key: K) {
        self.bits.remove(key.index());
    }

    pub fn pop_first(&mut self) -> Option<K> {
        self.bits.pop_first().map(K::from_index)
    }

    pub fn clear(&mut self) {
        self.bits.clear();
    }

    pub fn union_with(&mut self, other: &Self) -> bool {
        self.bits.union_with(&other.bits)
    }

    pub fn intersect_with(&mut self, other: &Self) -> bool {
        self.bits.intersect_with(&other.bits)
    }

    pub fn iter(&self) -> impl Iterator<Item = K> + '_ {
        self.bits.iter().map(K::from_index)
    }

    pub fn as_raw(&self) -> &BitSet {
        &self.bits
    }

    pub fn into_raw(self) -> BitSet {
        self.bits
    }
}
