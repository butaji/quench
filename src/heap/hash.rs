//! A table's hash part: open addressing with linear probing over (key, value) pairs, in one arena
//! block after a small header; no block until the first key. Keys are normalized
//! (`Table::norm_key`), so key equality is word equality. An empty entry has a nil key; a removed
//! one keeps its key with a nil value (so `next` can continue past it) until a rehash.

use super::arena::Arena;
use super::str::Str;
use crate::hash::{GOLDEN, HALF_BITS};
use crate::value::{TAG_STR, Value};

pub type Entry = (Value, Value);

#[repr(C)]
pub(crate) struct Block {
    /// Entries with a key (live or removed).
    used: u32,
    /// Entries: a power of two.
    pub(crate) cap: u32,
}

/// The part: null until it holds a key.
pub struct Hash(*mut Block);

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

fn block_size(cap: usize) -> usize {
    size_of::<Block>() + cap * size_of::<Entry>()
}

impl Hash {
    pub const EMPTY: Hash = Hash(std::ptr::null_mut());

    /// Entries with a key (live or removed).
    #[inline]
    fn used(&self) -> usize {
        // SAFETY: a non-null block is live.
        if self.0.is_null() { 0 } else { unsafe { (*self.0).used as usize } }
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.used() == 0
    }
    #[inline]
    pub(crate) fn ents(&self) -> &[Entry] {
        if self.0.is_null() {
            return &[];
        }
        // SAFETY: a live block holds `cap` initialized entries after its header.
        unsafe { std::slice::from_raw_parts(self.0.add(1).cast::<Entry>(), (*self.0).cap as usize) }
    }
    #[inline]
    pub(super) fn ents_mut(&mut self) -> &mut [Entry] {
        if self.0.is_null() {
            return &mut [];
        }
        // SAFETY: as `ents`, uniquely borrowed.
        unsafe { std::slice::from_raw_parts_mut(self.0.add(1).cast::<Entry>(), (*self.0).cap as usize) }
    }
    /// The entry index of `k`, if present.
    #[inline]
    pub(crate) fn find(&self, k: Value) -> Option<usize> {
        if self.is_empty() {
            return None;
        }
        let ents = self.ents();
        let mask = ents.len() - 1;
        let mut i = key_hash(k) & mask;
        loop {
            let e = ents[i].0;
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
    pub(crate) fn get(&self, k: Value) -> Value {
        self.find(k).map_or(Value::NIL, |i| self.ents()[i].1)
    }
    /// `self[k] = v`.
    pub(crate) fn set(&mut self, arena: &mut Arena, k: Value, v: Value) {
        if let Some(i) = self.find(k) {
            self.ents_mut()[i].1 = v;
            return;
        }
        if v.is_nil() {
            return;
        }
        if crate::hash::overloaded(self.used() + 1, self.ents().len()) {
            self.rehash(arena);
        }
        self.insert(k, v);
    }
    /// Places a new key; there is room.
    fn insert(&mut self, k: Value, v: Value) {
        let ents = self.ents_mut();
        let mask = ents.len() - 1;
        let mut i = key_hash(k) & mask;
        while !ents[i].0.is_nil() {
            i = (i + 1) & mask;
        }
        ents[i] = (k, v);
        // SAFETY: the block is live (it has room).
        unsafe { (*self.0).used += 1 };
    }
    pub(crate) fn rehash(&mut self, arena: &mut Arena) {
        let live = self.ents().iter().filter(|e| !e.1.is_nil()).count();
        let cap = ((live + 1) * 2).next_power_of_two().max(HASH_MIN);
        let old = std::mem::replace(self, Hash::alloc(arena, cap));
        old.ents().iter().filter(|e| !e.1.is_nil()).for_each(|&(k, v)| self.insert(k, v));
        old.free(arena);
    }
    fn alloc(arena: &mut Arena, cap: usize) -> Hash {
        let b = arena.alloc(block_size(cap)).cast::<Block>();
        // SAFETY: a fresh block sized for the header and `cap` entries.
        unsafe {
            b.write(Block { used: 0, cap: cap as u32 });
            std::slice::from_raw_parts_mut(b.add(1).cast::<Entry>(), cap).fill((Value::NIL, Value::NIL));
        }
        Hash(b)
    }
    /// A copy of the part in a block of its own: the same entries at the same places, so
    /// iteration visits them in the same order.
    pub(crate) fn duplicate(&self, arena: &mut Arena) -> Hash {
        if self.0.is_null() {
            return Hash::EMPTY;
        }
        let ents = self.ents();
        let h = Hash::alloc(arena, ents.len());
        // SAFETY: a fresh block of the same capacity; the headers are distinct blocks.
        unsafe {
            std::ptr::copy_nonoverlapping(ents.as_ptr(), h.0.add(1).cast::<Entry>(), ents.len());
            (*h.0).used = (*self.0).used;
        }
        h
    }
    /// Places every entry again by its key's hash, in the same block: a key hashed by its address
    /// (any key but a string) is placed by the address it has now, after its renaming.
    pub(crate) fn reseat(&mut self) {
        if self.0.is_null() {
            return;
        }
        let old: Vec<Entry> = self.ents().to_vec();
        self.ents_mut().fill((Value::NIL, Value::NIL));
        // SAFETY: the block is live.
        unsafe { (*self.0).used = 0 };
        for (k, v) in old.into_iter().filter(|e| !e.0.is_nil()) {
            self.insert(k, v);
        }
    }
    /// Frees the block.
    pub(crate) fn free(self, arena: &mut Arena) {
        if !self.0.is_null() {
            // SAFETY: a live block of this size, which leaves the table with `self`.
            unsafe { arena.free(self.0.cast(), block_size((*self.0).cap as usize)) }
        }
    }
    /// The first live entry at or after index `i`.
    pub(crate) fn next_from(&self, i: usize) -> Option<Entry> {
        self.ents().get(i..)?.iter().copied().find(|e| !e.1.is_nil())
    }
}
