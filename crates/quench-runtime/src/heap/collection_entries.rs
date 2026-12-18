//! The insertion-ordered entries of a Map or Set.
//!
//! Entries live in slots in insertion order, in side arenas (`arena_table`): a Map's or Set's
//! record (`ArenaEntries`) names its runs. Deleting an entry leaves a hole, so the position an
//! iterator or `forEach` holds keeps naming the same entry; holes are dropped by compaction,
//! which renumbers the collection's registered iterators. Each slot's key hash, folded to 32
//! bits, sits beside the slots in a parallel run: probes compare hashes before keys, and the key
//! index (flat tag and slot runs, probed a word of tags at a time) is built from the hashes once
//! a collection outgrows a linear scan and kept current by every mutation. The collector reads
//! only the slots.

use crate::value::Value;

/// Collections up to this size are searched by a linear scan: comparing a few keys costs
/// less than hashing the probe key and building an index.
const LINEAR_SCAN_ENTRIES: usize = 8;
/// Holes are compacted once they outnumber the live entries and reach this count, so a
/// compaction's linear cost is spread over at least as many deletes.
const MIN_COMPACTED_HOLES: usize = 16;

/// A slot count or position, which a collection keeps in 32 bits as its key index does.
fn slot_count(count: usize) -> u32 {
    u32::try_from(count).expect("a collection's slots fit 32 bits")
}

/// The key a deleted slot holds; no JavaScript value is the deleted sentinel.
const HOLE: Value = Value::DELETED;

mod arena_table;
mod index;
mod weak;
pub(crate) use arena_table::{
    ArenaEntry, CollectionArenas, CollectionReader, EntriesView, EntriesViewMut, payload_bytes_of, release_entries,
};
pub(crate) use weak::{WeakMapEntries, WeakSetEntries};

pub(crate) trait CollectionEntry: Copy {
    fn key(&self) -> Value;
}

impl CollectionEntry for Value {
    #[inline]
    fn key(&self) -> Value {
        *self
    }
}

impl CollectionEntry for (Value, Value) {
    #[inline]
    fn key(&self) -> Value {
        self.0
    }
}

/// How a compaction moved slots: an iterator positioned at slot `old` continues from
/// `new_slot(old)`.
pub(crate) struct Compaction {
    /// For each old slot (and one past the end), the live entries before it.
    live_before: Vec<usize>,
}

impl Compaction {
    pub(crate) fn new_slot(&self, old: usize) -> usize {
        let past_end = self.live_before.len() - 1;
        self.live_before[old.min(past_end)]
    }
}

/// A key hash folded to the 32 bits an index entry keeps.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn folded_hash(hash: u64) -> u32 {
    (hash ^ (hash >> u32::BITS)) as u32
}

/// The multiplier of the Fx hash: one multiply per word, whose product carries the input's
/// low bits into its high bits, where the key index reads its tags.
const FX_MULTIPLIER: u64 = 0x51_7c_c1_b7_27_22_0a_95;

/// The hash of a key's 64-bit word: the word's high half folded into its low half, then one
/// multiply. The fold brings a value's tag bits into the bits the multiply spreads, so small
/// integers' doubles, whose low bits are zero, still spread over the index's buckets.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn word_key_hash(word: u64) -> u64 {
    (word ^ (word >> u32::BITS)).wrapping_mul(FX_MULTIPLIER)
}

/// The SameValueZero hash of a number key: both zeros and every NaN hash alike, and every
/// other number by its bits (`word_key_hash`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn number_key_hash(number: f64) -> u64 {
    let bits = if number == 0.0 {
        0
    } else if number.is_nan() {
        f64::NAN.to_bits()
    } else {
        number.to_bits()
    };
    word_key_hash(bits)
}

impl super::Heap {
    /// The SameValueZero hash of a key that is no number: a string by its text hash, a
    /// BigInt by value, anything else by identity (its value word). Kept out of line, so a
    /// number key's hash stays a few inlined instructions.
    #[inline(never)]
    pub(crate) fn non_number_key_hash(&self, key: Value) -> u64 {
        use std::hash::{Hash, Hasher};
        if let Some(hash) = self.string_hash(key) {
            return u64::from(hash);
        }
        match self.get(key) {
            Some(super::Cell::BigInt(value)) => {
                let mut hasher = rustc_hash::FxHasher::default();
                value.hash(&mut hasher);
                hasher.finish()
            }
            Some(super::Cell::ExactInt64(value)) => {
                const EXACT_INT_HASH_SALT: u64 = 0x9e37_79b9_7f4a_7c15;
                let as_f64 = *value as f64;
                if *value != i64::MAX && (as_f64 as i64) == *value {
                    number_key_hash(as_f64)
                } else {
                    word_key_hash(*value as u64) ^ EXACT_INT_HASH_SALT
                }
            }
            _ => word_key_hash(key.to_bits()),
        }
    }
}

#[cfg(test)]
mod tests;
