//! The sparse index part of a table: elements past the array's end, keyed by index. Open
//! addressing over a flat array (linear probing, power-of-two capacity, Fibonacci hashing of the
//! index), so a lookup is O(1) amortized and no pointer is chased. Removal shifts the displaced
//! run back instead of leaving tombstones, so probe lengths stay bounded by the load.

use crate::repr::lattice::Repr;

/// Multiplier for Fibonacci hashing: spreads sparse, power-of-two-strided indices over the
/// high bits.
const FIBONACCI: u64 = 0x9E37_79B9_7F4A_7C15;
/// Smallest allocated capacity; a power of two, so the home shift is at most `u64::BITS - 3`.
const MIN_CAPACITY: usize = 8;
/// Capacity multiplier on growth.
const GROWTH_FACTOR: usize = 2;
/// The table grows when `len / capacity` would exceed `LOAD_NUM / LOAD_DEN` (3/4).
const LOAD_NUM: usize = 3;
const LOAD_DEN: usize = 4;

#[derive(Clone, Copy, Debug)]
struct Entry {
    index: u64,
    repr: Repr,
    word: u64,
}

/// Index-keyed elements with their representations: `(index, repr, word)`.
#[derive(Default)]
pub struct Sparse {
    /// Capacity is zero (unallocated) or a power of two; `None` marks a vacant slot.
    slots: Vec<Option<Entry>>,
    len: usize,
}

impl Sparse {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn get(&self, index: u64) -> Option<(Repr, u64)> {
        let at = self.probe(index).ok()?;
        self.slots[at].map(|e| (e.repr, e.word))
    }

    /// Stores the element at `index`, replacing any entry already there.
    pub fn put(&mut self, index: u64, repr: Repr, word: u64) {
        if (self.len + 1) * LOAD_DEN > self.slots.len() * LOAD_NUM {
            self.grow();
        }
        let entry = Entry { index, repr, word };
        match self.probe(index) {
            Ok(at) => self.slots[at] = Some(entry),
            Err(vacant) => {
                self.slots[vacant] = Some(entry);
                self.len += 1;
            }
        }
    }

    /// Removes and returns the element at `index`.
    pub fn take(&mut self, index: u64) -> Option<(Repr, u64)> {
        let hole = self.probe(index).ok()?;
        let found = self.slots[hole]?;
        self.slots[hole] = None;
        self.len -= 1;
        self.shift_back(hole);
        Some((found.repr, found.word))
    }

    /// The home position of `index` in a table of `capacity` slots (a power of two, at least
    /// `MIN_CAPACITY`): the top `log2(capacity)` bits of the multiplicative hash.
    fn home(&self, index: u64) -> usize {
        let bits = self.slots.len().trailing_zeros();
        (index.wrapping_mul(FIBONACCI) >> (u64::BITS - bits)) as usize
    }

    /// `Ok(position)` of `index`'s entry, or `Err(position)` of the vacant slot ending its probe.
    /// An unallocated table has no entries and no vacant slot to report; `Err(0)` is never used
    /// for insertion because `put` grows the table first.
    fn probe(&self, index: u64) -> Result<usize, usize> {
        if self.slots.is_empty() {
            return Err(0);
        }
        let mask = self.slots.len() - 1;
        let mut at = self.home(index);
        loop {
            match self.slots[at] {
                None => return Err(at),
                Some(e) if e.index == index => return Ok(at),
                Some(_) => at = (at + 1) & mask,
            }
        }
    }

    fn grow(&mut self) {
        let capacity = (self.slots.len() * GROWTH_FACTOR).max(MIN_CAPACITY);
        let old = std::mem::replace(&mut self.slots, vec![None; capacity]);
        for entry in old.into_iter().flatten() {
            let vacant = self.probe(entry.index).unwrap_or_else(|at| at);
            self.slots[vacant] = Some(entry);
        }
    }

    /// Backward-shift deletion after `hole` was emptied: each following entry whose probe run
    /// passes through `hole` moves into it, so no lookup ever stops at a false vacancy.
    fn shift_back(&mut self, mut hole: usize) {
        let mask = self.slots.len() - 1;
        let mut at = (hole + 1) & mask;
        while let Some(entry) = self.slots[at] {
            let home = self.home(entry.index);
            let dist_home = at.wrapping_sub(home) & mask;
            let dist_hole = at.wrapping_sub(hole) & mask;
            if dist_hole <= dist_home {
                self.slots[hole] = Some(entry);
                self.slots[at] = None;
                hole = at;
            }
            at = (at + 1) & mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_overwrite_and_take() {
        let mut s = Sparse::new();
        assert_eq!(s.get(5), None);
        s.put(5, Repr::I64, 50);
        s.put(5, Repr::F64, 1.5f64.to_bits());
        assert_eq!(s.len(), 1);
        assert_eq!(s.get(5), Some((Repr::F64, 1.5f64.to_bits())));
        assert_eq!(s.take(5), Some((Repr::F64, 1.5f64.to_bits())));
        assert!(s.is_empty());
        assert_eq!(s.take(5), None);
    }

    /// Indices sharing their low bits (stride 1024) collide on a naive mask; the multiplicative
    /// hash must still find each one after repeated growth.
    #[test]
    fn grows_over_a_thousand_sparse_indices() {
        let mut s = Sparse::new();
        for i in 0..1000u64 {
            s.put(i * 1024 + 3, Repr::I64, i);
        }
        assert_eq!(s.len(), 1000);
        for i in 0..1000u64 {
            assert_eq!(s.get(i * 1024 + 3), Some((Repr::I64, i)), "index {i}");
        }
        assert_eq!(s.get(1), None);
    }

    #[test]
    fn take_keeps_colliding_run_reachable() {
        let mut s = Sparse::new();
        for i in 0..1000u64 {
            s.put(i * 1024 + 3, Repr::I64, i);
        }
        for i in (0..1000u64).step_by(2) {
            assert_eq!(s.take(i * 1024 + 3), Some((Repr::I64, i)));
        }
        assert_eq!(s.len(), 500);
        for i in 0..1000u64 {
            let expect = (i % 2 == 1).then_some((Repr::I64, i));
            assert_eq!(s.get(i * 1024 + 3), expect, "index {i}");
        }
    }

    #[test]
    fn reinsert_after_removal_reuses_the_run() {
        let mut s = Sparse::new();
        for i in 0..20u64 {
            s.put(i, Repr::Bool, i & 1);
        }
        for i in 0..20u64 {
            assert!(s.take(i).is_some());
        }
        assert!(s.is_empty());
        s.put(7, Repr::Bool, 1);
        assert_eq!(s.get(7), Some((Repr::Bool, 1)));
    }
}
