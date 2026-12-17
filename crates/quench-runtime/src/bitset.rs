//! Sets of small indices, one bit each: the one bitset every analysis and table shares.
//!
//! `BitSet` keeps two words inline, so a set of up to 128 members (most frames' registers,
//! most functions' slots) allocates nothing; `BitRows` keeps one equal-width row per program
//! point in a single flat buffer, for dataflow over blocks or instructions.

use smallvec::SmallVec;

mod typed;
pub use typed::TypedBitSet;

pub const WORD_BITS: usize = u64::BITS as usize;
/// Bits in a byte: the packing unit of `words_from_le_bytes`.
const BYTE_BITS: usize = u8::BITS as usize;
/// Words kept inline: 128 members without allocation.
pub(crate) const INLINE_WORDS: usize = 2;

/// The members of the bits of word `index`, ascending.
pub fn word_members(index: usize, mut word: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        (word != 0).then(|| {
            let bit = word.trailing_zeros() as usize;
            word &= word - 1;
            index * WORD_BITS + bit
        })
    })
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn slot_bit(index: usize) -> (usize, u64) {
    (index / WORD_BITS, 1_u64 << (index % WORD_BITS))
}

/// The membership words of `len` bits packed little-endian in `bytes`, eight per byte; bits
/// past `len` are dropped.
pub(crate) fn words_from_le_bytes(len: usize, bytes: &[u8]) -> Vec<u64> {
    let mut words = vec![0; words_for(len)];
    for (byte, &bits) in bytes.iter().enumerate().take(len.div_ceil(BYTE_BITS)) {
        words[byte / BYTE_BITS] |= u64::from(bits) << (byte % BYTE_BITS * BYTE_BITS);
    }
    if !len.is_multiple_of(WORD_BITS)
        && let Some(last) = words.last_mut()
    {
        *last &= (1 << (len % WORD_BITS)) - 1;
    }
    words
}

/// Whether bit `index` of the membership words `words` (`BitSet::words`) is set; false past
/// their end. For a set stored as its words alone, as a compact record keeps one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn words_contain(words: &[u64], index: usize) -> bool {
    let (word, bit) = slot_bit(index);
    words.get(word).is_some_and(|&word| word & bit != 0)
}

pub const fn words_for(len: usize) -> usize {
    len.div_ceil(WORD_BITS)
}

/// A fixed-capacity bitset over `0..WORDS * WORD_BITS`, constructible in `const`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConstBitSet<const WORDS: usize>([u64; WORDS]);

impl<const WORDS: usize> ConstBitSet<WORDS> {
    pub(crate) const fn empty() -> Self {
        Self([0; WORDS])
    }

    /// Pack a static table of membership flags in index order.
    pub const fn from_flags(flags: &[bool]) -> Self {
        assert!(words_for(flags.len()) <= WORDS);
        let mut set = Self::empty();
        let mut index = 0;
        while index < flags.len() {
            if flags[index] {
                set.insert(index);
            }
            index += 1;
        }
        set
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn insert(&mut self, index: usize) {
        let (word, bit) = slot_bit(index);
        self.0[word] |= bit;
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn contains(&self, index: usize) -> bool {
        let (word, bit) = slot_bit(index);
        word < WORDS && self.0[word] & bit != 0
    }
}

/// A set of indices below `len`, which `grow` raises.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BitSet {
    words: SmallVec<[u64; INLINE_WORDS]>,
    len: usize,
}

impl BitSet {
    /// The empty set with no bound: a lattice's `TOP` or `BOTTOM` constant, which grows to the width of
    /// whatever it joins with.
    pub const EMPTY: Self = Self {
        words: SmallVec::new_const(),
        len: 0,
    };

    /// An empty set of indices below `len`.
    pub fn new(len: usize) -> Self {
        Self {
            words: smallvec::smallvec![0; words_for(len)],
            len,
        }
    }

    /// The set of indices below `len` that `member` accepts.
    pub fn from_fn(len: usize, mut member: impl FnMut(usize) -> bool) -> Self {
        let mut set = Self::new(len);
        (0..len).filter(|&index| member(index)).for_each(|index| {
            let (word, bit) = slot_bit(index);
            set.words[word] |= bit;
        });
        set
    }

    /// The bound every member stays below.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn contains(&self, index: usize) -> bool {
        let (word, bit) = slot_bit(index);
        index < self.len && self.words[word] & bit != 0
    }

    /// Adds `index`, which must be below `len`; whether it was absent.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn insert(&mut self, index: usize) -> bool {
        debug_assert!(index < self.len, "bit {index} of a set of {}", self.len);
        let (word, bit) = slot_bit(index);
        let absent = self.words[word] & bit == 0;
        self.words[word] |= bit;
        absent
    }

    /// Adds `index` when it is below `len`; `None` (nothing added) otherwise.
    pub fn checked_insert(&mut self, index: usize) -> Option<bool> {
        (index < self.len).then(|| self.insert(index))
    }

    /// Adds `index`, first raising `len` past it when needed; whether it was absent.
    pub fn insert_growing(&mut self, index: usize) -> bool {
        if index >= self.len {
            self.grow(index + 1);
        }
        self.insert(index)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn remove(&mut self, index: usize) {
        if index < self.len {
            let (word, bit) = slot_bit(index);
            self.words[word] &= !bit;
        }
    }

    /// Removes and returns the lowest member.
    pub fn pop_first(&mut self) -> Option<usize> {
        self.pop_from(&mut 0)
    }

    /// Pop the lowest member starting at the given word, skipping empty
    /// words once. A worklist rewinds this cursor when it schedules a point.
    #[inline]
    pub(crate) fn pop_from(&mut self, cursor: &mut usize) -> Option<usize> {
        while let Some(word) = self.words.get_mut(*cursor) {
            if *word != 0 {
                let index = *cursor * WORD_BITS + word.trailing_zeros() as usize;
                *word &= *word - 1;
                return Some(index);
            }
            *cursor += 1;
        }
        None
    }

    /// Raises the bound to `len`; new positions are not members.
    pub(crate) fn grow(&mut self, len: usize) {
        if len > self.len {
            // Consecutive IDs extend the logical domain one bit at a time.
            // Padding is already zero, so only new words need initialization.
            let count = words_for(len);
            if count > self.words.len() {
                self.words.resize(count, 0);
            }
            self.len = len;
        }
    }

    /// Removes every member, keeping the bound.
    pub fn clear(&mut self) {
        self.words.fill(0);
    }

    /// Clear one packed row without disturbing its neighbours in the boundary words.
    pub(crate) fn clear_range(&mut self, range: std::ops::Range<usize>) {
        if range.is_empty() {
            return;
        }
        debug_assert!(range.end <= self.len);
        let (first, low) = slot_bit(range.start);
        let (last, high) = slot_bit(range.end - 1);
        let prefix = low - 1;
        let suffix = !(high | (high - 1));
        let words = &mut self.words[first..=last];
        if first == last {
            words[0] &= prefix | suffix;
        } else {
            words[0] &= prefix;
            words[last - first] &= suffix;
            words[1..last - first].fill(0);
        }
    }

    /// Removes every member and sets the bound to `len`, reusing the words' storage.
    pub(crate) fn reset(&mut self, len: usize) {
        self.words.clear();
        self.words.resize(words_for(len), 0);
        self.len = len;
    }

    /// Adds every member of `other`; whether this set grew.
    pub fn union_with(&mut self, other: &Self) -> bool {
        self.grow(other.len);
        let mut grew = false;
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            let next = *word | other;
            grew |= next != *word;
            *word = next;
        }
        grew
    }

    /// Retain common members, preserving the receiver's bound. Report membership changes.
    pub fn intersect_with(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (index, word) in self.words.iter_mut().enumerate() {
            let next = *word & other.words.get(index).copied().unwrap_or(0);
            changed |= next != *word;
            *word = next;
        }
        changed
    }

    /// Removes every member of `other`.
    pub(crate) fn subtract(&mut self, other: &Self) {
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word &= !other;
        }
    }

    /// The members, ascending.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.words
            .iter()
            .enumerate()
            .flat_map(|(index, &word)| word_members(index, word))
    }

    /// One flag per index below `len`: whether the index is a member.
    pub(crate) fn flags(&self) -> impl Iterator<Item = bool> + '_ {
        (0..self.len).map(|index| self.contains(index))
    }

    /// Appends one index per flag, a member where the flag is true; `len` grows by the count.
    pub(crate) fn extend_flags(&mut self, flags: impl IntoIterator<Item = bool>) {
        for flag in flags {
            let index = self.len;
            self.grow(index + 1);
            if flag {
                self.insert(index);
            }
        }
    }

    /// The membership words, lowest index first.
    #[inline]
    pub(crate) fn words(&self) -> &[u64] {
        &self.words
    }

    /// Whether the words spilled to the heap.
    #[cfg(test)]
    pub(crate) fn spilled(&self) -> bool {
        self.words.spilled()
    }
}

/// One equal-width row of bits per point, in one flat buffer.
#[derive(Clone, Debug, Default)]
pub struct BitRows {
    words: usize,
    bits: Vec<u64>,
}

impl BitRows {
    /// `points` empty rows of `len` bits each.
    pub(crate) fn new(points: usize, len: usize) -> Self {
        let words = words_for(len);
        Self {
            words,
            bits: vec![0; points * words],
        }
    }

    pub fn row(&self, point: usize) -> &[u64] {
        &self.bits[point * self.words..(point + 1) * self.words]
    }

    pub(crate) fn row_mut(&mut self, point: usize) -> &mut [u64] {
        &mut self.bits[point * self.words..(point + 1) * self.words]
    }

    /// Joins `state` into `point`'s row; whether the row grew.
    pub(crate) fn join(&mut self, point: usize, state: &[u64]) -> bool {
        let row = self.row_mut(point);
        let mut grew = false;
        for (word, incoming) in row.iter_mut().zip(state) {
            let next = *word | incoming;
            grew |= next != *word;
            *word = next;
        }
        grew
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_packed_ranges_preserves_both_neighbours() {
        let len = 3 * WORD_BITS + 1;
        let original = BitSet::from_fn(len, |i| i % 3 != 1);
        for start in 0..=len {
            for end in start..=len {
                let mut actual = original.clone();
                actual.clear_range(start..end);
                for i in 0..len {
                    assert_eq!(actual.contains(i), original.contains(i) && !(start..end).contains(&i));
                }
            }
        }
    }

    #[test]
    fn static_flags_cross_words_and_leave_padding_clear() {
        const LEN: usize = 2 * WORD_BITS + 1;
        const SET: ConstBitSet<{ words_for(LEN) }> = {
            let mut flags = [false; LEN];
            flags[WORD_BITS - 1] = true;
            flags[WORD_BITS] = true;
            flags[LEN - 1] = true;
            ConstBitSet::from_flags(&flags)
        };
        for index in 0..=LEN + WORD_BITS {
            assert_eq!(
                SET.contains(index),
                [WORD_BITS - 1, WORD_BITS, LEN - 1].contains(&index)
            );
        }
    }

    #[test]
    fn small_sets_stay_inline_and_iterate_in_order() {
        let mut set = BitSet::new(128);
        assert!(!set.spilled());
        for index in [127, 0, 64, 63] {
            assert!(set.insert(index));
        }
        assert!(!set.insert(64));
        assert_eq!(set.iter().collect::<Vec<_>>(), [0, 63, 64, 127]);
        set.remove(63);
        assert!(!set.contains(63) && set.contains(127) && !set.contains(500));
        assert_eq!(set.checked_insert(128), None);
    }

    #[test]
    fn growth_preserves_exact_bounds_across_words_and_spills() {
        let mut bits = BitSet::EMPTY;
        for index in 0..=WORD_BITS * (INLINE_WORDS + 1) {
            assert!(bits.insert_growing(index));
            assert_eq!(bits.len(), index + 1);
            assert_eq!(bits.checked_insert(index + 1), None);
            assert!(!bits.insert_growing(index / 2));
            assert_eq!(bits.len(), index + 1);
        }
        bits.reset(1);
        bits.grow(WORD_BITS);
        assert!(bits.is_empty());
        assert!(bits.insert_growing(WORD_BITS * 4));
        assert_eq!(bits.iter().collect::<Vec<_>>(), [WORD_BITS * 4]);
    }

    #[test]
    fn growing_and_predicates_round_trip() {
        let mut set = BitSet::default();
        assert!(set.insert_growing(300));
        assert!(set.spilled() && set.len() == 301 && set.contains(300));
        assert!(
            words_contain(set.words(), 300)
                && !words_contain(set.words(), 301)
                && !words_contain(&[], 0)
        );
        assert_eq!(words_from_le_bytes(10, &[0xff, 0xff]), [0x3ff]);
        assert_eq!(
            words_from_le_bytes(72, &[1, 0, 0, 0, 0, 0, 0, 0x80, 2]),
            [0x8000_0000_0000_0001, 2]
        );
        let flags = [true, false, false, true];
        let set = BitSet::from_fn(4, |index| flags[index]);
        assert_eq!(
            (0..4).map(|index| set.contains(index)).collect::<Vec<_>>(),
            flags
        );
    }

    #[test]
    fn joins_across_bounds_preserve_only_members() {
        let mut short = BitSet::from_fn(2, |i| i == 1);
        let long = BitSet::from_fn(193, |i| matches!(i, 0 | 64 | 192));
        assert!(short.union_with(&long));
        assert_eq!(short.iter().collect::<Vec<_>>(), [0, 1, 64, 192]);
        let prefix = BitSet::from_fn(1, |_| true);
        assert!(short.intersect_with(&prefix));
        assert!(!short.intersect_with(&prefix));
        assert_eq!(short.iter().collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn set_algebra_reports_growth() {
        let mut left = BitSet::from_fn(70, |index| index % 2 == 0);
        let right = BitSet::from_fn(70, |index| index % 3 == 0);
        assert!(left.union_with(&right));
        assert!(!left.union_with(&right));
        left.subtract(&right);
        assert!(left.contains(2) && !left.contains(3) && !left.contains(6));
        let mut rows = BitRows::new(2, 70);
        assert!(rows.join(1, right.words()));
        assert!(!rows.join(1, right.words()));
        assert_eq!(rows.row(1), right.words());
        assert!(rows.row(0).iter().all(|&word| word == 0));
    }
}
