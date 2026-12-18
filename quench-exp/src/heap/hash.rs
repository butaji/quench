//! A table's hash part: open addressing with linear probing over (key, value) pairs. Keys are
//! normalized (`Table::norm_key`), so key equality is word equality. An empty entry has a nil key;
//! a removed one keeps its key with a nil value (so `next` can continue past it) until a rehash.

use super::str::Str;
use crate::hash::{GOLDEN, HALF_BITS};
use crate::value::{TAG_STR, Value};

#[derive(Default)]
pub struct Hash {
    pub ents: Vec<(Value, Value)>,
    /// Entries with a key (live or removed).
    used: usize,
}

/// Smallest capacity once the part holds anything (a power of two).
const HASH_MIN: usize = 4;

#[inline]
fn key_hash(k: Value) -> usize {
    let h = if k.is(TAG_STR) {
        // SAFETY: a string key is a live string.
        u64::from(unsafe { (*k.as_ptr::<Str>()).hash })
    } else {
        k.0 ^ (k.0 >> HALF_BITS)
    };
    (h.wrapping_mul(GOLDEN) >> HALF_BITS) as usize
}

impl Hash {
    pub fn with_capacity(n: usize) -> Hash {
        let mut h = Hash::default();
        if n > 0 {
            h.ents = vec![(Value::NIL, Value::NIL); (n * 2).next_power_of_two().max(HASH_MIN)];
        }
        h
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.used == 0
    }
    /// The entry index of `k`, if present.
    #[inline]
    pub fn find(&self, k: Value) -> Option<usize> {
        if self.used == 0 {
            return None;
        }
        let mask = self.ents.len() - 1;
        let mut i = key_hash(k) & mask;
        loop {
            let e = self.ents[i].0;
            if e == k {
                return Some(i);
            }
            if e.is_nil() {
                return None;
            }
            i = (i + 1) & mask;
        }
    }
    #[inline]
    pub fn get(&self, k: Value) -> Value {
        self.find(k).map_or(Value::NIL, |i| self.ents[i].1)
    }
    /// `self[k] = v`; returns the bytes the part grew by.
    pub fn set(&mut self, k: Value, v: Value) -> usize {
        if let Some(i) = self.find(k) {
            self.ents[i].1 = v;
            return 0;
        }
        if v.is_nil() {
            return 0;
        }
        let grown = if (self.used + 1) * 4 > self.ents.len() * 3 { self.rehash() } else { 0 };
        let mask = self.ents.len() - 1;
        let mut i = key_hash(k) & mask;
        while !self.ents[i].0.is_nil() {
            i = (i + 1) & mask;
        }
        self.ents[i] = (k, v);
        self.used += 1;
        grown
    }
    fn rehash(&mut self) -> usize {
        let live: Vec<_> = self.ents.iter().copied().filter(|e| !e.1.is_nil()).collect();
        let cap = ((live.len() + 1) * 2).next_power_of_two().max(HASH_MIN);
        let before = self.bytes();
        self.ents = vec![(Value::NIL, Value::NIL); cap];
        self.used = 0;
        for (k, v) in live {
            self.set(k, v);
        }
        self.bytes().saturating_sub(before)
    }
    pub fn bytes(&self) -> usize {
        self.ents.capacity() * size_of::<(Value, Value)>()
    }
    /// The first live entry at or after index `i`.
    pub fn next_from(&self, mut i: usize) -> Option<(Value, Value)> {
        while i < self.ents.len() {
            let e = self.ents[i];
            if !e.1.is_nil() {
                return Some(e);
            }
            i += 1;
        }
        None
    }
}
