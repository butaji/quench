//! Memoized answers about non-dictionary shapes. Such a shape never changes once created, so
//! what it says about a key or a slot is a fact of the pair: the memo answers a repeated
//! question with one probe instead of a walk down the shape's transition chain. A symbol key
//! a live shape names is kept alive by that shape (`append_shape_roots`), so no entry can be
//! reached through a reused symbol. Entries are dropped whenever shape ids or atoms are
//! reassigned (shape compaction, VM reset).

use std::cell::{Cell, OnceCell};
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::ptr::NonNull;
use quench_edge::ShapeId;

/// Entries of the direct-mapped shape memos (`DirectMappedTable`). Memory-first (TOD-123): 1024
/// entries, a quarter of the 4096 sized for the Node HTTP stack's working set.
const SHAPE_MEMO_ENTRIES: usize = 1 << 10;

/// A direct-mapped table of `ENTRIES` entries (a power of two above one), allocated on the first
/// record. A memo a program never records into costs no memory: built at VM construction, the memos
/// cost every run 48 to 254 KiB of peak RSS on V8-v7 whether or not it used private names, symbol
/// keys or enumeration. The entries are fresh zero pages (`site_table::storage`) whose zero bits are
/// empty entries, so only a page an entry was recorded on becomes resident: writing every entry empty
/// had made the whole table resident at its first record (the symbol-load proofs' 224 KiB on every
/// V8-v7 row).
pub(super) struct DirectMappedTable<T: Copy, const ENTRIES: usize> {
    entries: OnceCell<ZeroedEntries<Entry<T>, ENTRIES>>,
}

/// One entry: empty while `full` is false, which is its zero bits.
struct Entry<T: Copy> {
    full: Cell<bool>,
    value: Cell<MaybeUninit<T>>,
}

/// A fixed entry column followed by an optional word column. The mapping
/// stays put for dependency readers. Its size is a type parameter, leaving
/// one word for the regions written since the last full retirement.
pub(super) struct ZeroedEntries<E, const N: usize, U = ()> {
    base: NonNull<E>,
    written: Cell<u64>,
    words: PhantomData<U>,
}

impl<E, const N: usize, U> ZeroedEntries<E, N, U> {
    const REGION: usize = N.div_ceil(u64::BITS as usize);
    const BYTES: usize = (N * (size_of::<E>() + size_of::<U>()))
        .next_multiple_of(super::site_table::MAPPING_GRANULE_BYTES);

    /// # Safety
    /// Zero bits must be valid empty values of E and U. Neither may need drop.
    pub(super) unsafe fn new() -> Self {
        const {
            assert!(N > 0 && size_of::<E>() > 0);
            assert!(align_of::<E>() <= super::site_table::MAPPING_GRANULE_BYTES);
            assert!(align_of::<U>() <= super::site_table::MAPPING_GRANULE_BYTES);
            assert!((N * size_of::<E>()).is_multiple_of(align_of::<U>()));
        };
        let base = super::site_table::storage::map_zeroed(Self::BYTES).cast();
        Self {
            base,
            written: Cell::new(0),
            words: PhantomData,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn base(&self) -> NonNull<E> {
        self.base
    }

    #[inline]
    fn entries(&self) -> &[E] {
        // SAFETY: the mapping holds N entries, and zero bits are a valid (empty) entry.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), N) }
    }

    /// A write to either an empty or a reused slot makes its region live.
    /// Individual retirements can only remove answers, so need no bookkeeping.
    #[inline]
    fn record(&self, index: usize) -> &E {
        let entry = &self.entries()[index];
        self.written
            .set(self.written.get() | (1 << (index / Self::REGION)));
        entry
    }

    fn regions(&self, mask: u64) -> impl Iterator<Item = &[E]> {
        crate::bitset::word_members(0, mask).map(move |bit| {
            let start = bit * Self::REGION;
            &self.entries()[start..(start + Self::REGION).min(N)]
        })
    }

    /// Called only by full clears, with no callbacks between entries.
    fn drain_written(&self) -> impl Iterator<Item = &E> {
        self.regions(self.written.replace(0)).flatten()
    }

    /// The auxiliary word is meaningful only while its entry is live.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn word_of(&self, index: usize) -> &U {
        assert!(index < N);
        // SAFETY: the aligned word column follows N entries in this mapping.
        unsafe { &*self.base.as_ptr().add(N).cast::<U>().add(index) }
    }
}

impl<T: Copy, const N: usize, U> ZeroedEntries<Cell<T>, N, U> {
    #[inline]
    pub(super) fn read(&self, index: usize) -> T {
        self.entries()[index].get()
    }

    #[inline]
    pub(super) fn write(&self, index: usize, value: T) {
        self.record(index).set(value);
    }

    pub(super) fn clear(&self)
    where
        T: super::lazy_table::EmptyEntry,
    {
        for entry in self.drain_written() {
            entry.set(T::EMPTY);
        }
    }
}

impl<E, const N: usize, U> Drop for ZeroedEntries<E, N, U> {
    fn drop(&mut self) {
        // SAFETY: the mapping is this table's, and nothing reads it after the drop.
        unsafe { super::site_table::storage::unmap(self.base.cast(), Self::BYTES) };
    }
}

// SAFETY: the entries own their mapping as a `Box` owns its slice.
unsafe impl<E: Send, const N: usize, U: Send> Send for ZeroedEntries<E, N, U> {}

impl<T: Copy, const ENTRIES: usize> Default for DirectMappedTable<T, ENTRIES> {
    fn default() -> Self {
        Self {
            entries: OnceCell::new(),
        }
    }
}

impl<T: Copy, const ENTRIES: usize> DirectMappedTable<T, ENTRIES> {
    const POWER_OF_TWO: () = assert!(ENTRIES.is_power_of_two() && ENTRIES > 1);

    /// The entry at `index`, if one was recorded since the last clear.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get(&self, index: usize) -> Option<T> {
        let entry = &self.entries.get()?.entries()[index];
        // SAFETY: a full entry holds the value `set` wrote.
        entry
            .full
            .get()
            .then(|| unsafe { entry.value.get().assume_init() })
    }

    /// Records `value` at `index`, replacing what the entry held.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn set(&self, index: usize, value: T) {
        let () = Self::POWER_OF_TWO;
        let entries = match self.entries.get() {
            Some(entries) => entries,
            None => self.allocate(),
        };
        let entry = entries.record(index);
        entry.value.set(MaybeUninit::new(value));
        entry.full.set(true);
    }

    /// The first record's allocation, kept out of line so the record and probe paths that
    /// inline `set` and `get` stay as small as the eager table's: inlined, it cost DeltaBlue
    /// `--jit` about 8%.
    #[cold]
    #[inline(never)]
    fn allocate(&self) -> &ZeroedEntries<Entry<T>, ENTRIES> {
        // SAFETY: zero is an unset full flag, with a MaybeUninit payload and no word.
        self.entries.get_or_init(|| unsafe { ZeroedEntries::new() })
    }

    /// Empties the entry at `index`, a slot `set` recorded.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn clear_at(&self, index: usize) {
        if let Some(entries) = self.entries.get() {
            entries.entries()[index].full.set(false);
        }
    }

    pub(super) fn clear(&self) {
        if let Some(table) = self.entries.get() {
            for entry in table.drain_written() {
                entry.full.set(false);
            }
        }
    }

    /// Keeps the recorded entries `keep` accepts and empties the rest.
    pub(super) fn retain(&self, keep: impl Fn(&T) -> bool) {
        for entry in self
            .entries
            .get()
            .into_iter()
            .flat_map(|table| table.regions(table.written.get()).flatten())
        {
            // SAFETY: a full entry holds the value `set` wrote.
            if entry.full.get() && !keep(&unsafe { entry.value.get().assume_init() }) {
                entry.full.set(false);
            }
        }
    }
}

/// One question kind about shapes: `K` names what is asked of a shape, `V` is the answer. Its `ENTRIES` entries are
/// placed by `I`'s index of the (shape, key) pair (`MemoIndex`).
pub(super) struct ShapeMemo<K: Copy + Eq + Hash, V: Copy, const ENTRIES: usize, I: MemoIndex<K> = DirectMapped> {
    entries: DirectMappedTable<(ShapeId, K, V), ENTRIES>,
    index: PhantomData<I>,
}

/// Where a `ShapeMemo` places a (shape, key) pair among its `1 << bits` entries.
pub(super) trait MemoIndex<K> {
    /// The entry `key` in `shape` maps to.
    fn index(shape: ShapeId, key: &K, bits: u32) -> usize;
}

/// The top bits of the Fx hash of the pair (`direct_mapped_index`).
pub(super) struct DirectMapped;

impl<K: Hash> MemoIndex<K> for DirectMapped {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn index(shape: ShapeId, key: &K, bits: u32) -> usize {
        direct_mapped_index((shape, key), 1 << bits)
    }
}

/// The Fibonacci hash of a shape and an atom (`shape_key_index`), the megamorphic stub cache's index.
pub(super) struct ShapeKeyIndex;

impl MemoIndex<super::Atom> for ShapeKeyIndex {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn index(shape: ShapeId, key: &super::Atom, bits: u32) -> usize {
        shape_key_index(shape, key.raw(), bits)
    }
}

/// The slot a property key has in a shape, or `None` for its absence.
pub(super) type ShapeSlotMemo = ShapeMemo<super::property_key::PropertyKey, Option<u32>, SHAPE_MEMO_ENTRIES>; // AUDIT(TOD-2538 #68) open work order (do it, then delete this comment; never delete it unfixed): build each shape's slot index at shape creation from the parent shape's index, then delete this memo and its use in vm.rs.
/// The attributes a slot has in a shape, as its transition chain gives them.
pub(super) type ShapeAttributeMemo = ShapeMemo<u32, Option<super::ShapeAttributes>, SHAPE_MEMO_ENTRIES>;
/// The shape an empty object of a shape reaches by a plain copy (`Vm::copy_plain_properties`)
/// of a source of the keyed shape: its enumerable data properties added in order.
pub(super) type PlainCopyShapeMemo = ShapeMemo<ShapeId, ShapeId, SHAPE_MEMO_ENTRIES>;
/// What `PlainAssignShapeMemo` answers for a target: the shape the copy reached, and, for a source whose contiguous
/// slot words encode as the reached shape's (`Heap::slot_encodings_match`), the owner epoch that proof holds
/// under (`words`), so the words may be copied as they are.
#[derive(Clone, Copy)]
pub(super) struct PlainAssignShape {
    /// The shape the copy reached.
    pub(super) shape: ShapeId,
    /// The owner epoch under which the source's words are the reached shape's words, if proved.
    pub(super) words: Option<u64>,
}

/// The pre-copy identities. A Set depends on the target prototype as well as both shapes.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(super) struct CopySite {
    pub(super) target: ShapeId,
    pub(super) source: ShapeId,
    pub(super) prototype: super::Value,
}

type HeldAssignment = super::cache_dependents::HeldCache<PlainAssignShape>;

/// A chain retirement empties the answer at the write. Only a successful Set can publish one.
#[derive(Default)]
pub(super) struct PlainAssignShapeMemo {
    entries: std::cell::RefCell<Vec<Option<(CopySite, HeldAssignment)>>>,
}

impl PlainAssignShapeMemo {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get(&self, site: CopySite) -> Option<PlainAssignShape> {
        let entries = self.entries.borrow();
        let (recorded, held) = entries.get(direct_mapped_index(site, SHAPE_MEMO_ENTRIES))?.as_ref()?;
        if *recorded != site {
            return None;
        }
        held.with(|value| *value)
    }

    fn record(&self, site: CopySite, held: HeldAssignment) {
        let mut entries = self.entries.borrow_mut();
        if entries.is_empty() {
            entries.resize_with(SHAPE_MEMO_ENTRIES, || None);
        }
        entries[direct_mapped_index(site, SHAPE_MEMO_ENTRIES)] = Some((site, held));
    }

    pub(super) fn clear(&self) {
        self.entries.borrow_mut().clear();
    }
}

impl super::Vm {
    /// Publish once after a copy into an empty non-prototype. Its writes preserved the chain
    /// we walked. Raw words additionally require the entire storage in order and matching owners.
    pub(super) fn record_assign_shape_proof(
        &mut self,
        site: CopySite,
        shape: ShapeId,
        slots: &super::enumerable_key_memo::EnumerableSlots,
    ) {
        let words = (slots.contiguous() && self.heap.slot_encodings_match(site.source, shape, slots.len()))
            .then(|| self.heap.slot_encoding_epoch());
        let entry = PlainAssignShape { shape, words };
        if let Some(held) = HeldAssignment::hold(entry, |dep| self.hold_chain_to_end(site.prototype, dep)) {
            self.shape.plain_assign.record(site, held);
        }
    }
}

/// The entry `key` maps to in a direct-mapped table of `entries`, a power of two above one:
/// the top bits of its Fx hash. An Fx hash's low bits depend only on its input's low bits,
/// so masking them would crowd keys built from small shape ids and heap indices into a few
/// entries, which then evict each other on every use.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn direct_mapped_index(key: impl Hash, entries: usize) -> usize {
    debug_assert!(entries.is_power_of_two() && entries > 1);
    direct_mapped_index_by_shift(key, direct_mapped_shift(entries))
}

/// The shift that keeps the top bits of a hash naming one of `entries`
/// (`direct_mapped_index`), for a table that derives it once for its size.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) const fn direct_mapped_shift(entries: usize) -> u32 {
    u64::BITS - entries.trailing_zeros()
}

/// `direct_mapped_index` of a table whose size `shift` names (`direct_mapped_shift`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn direct_mapped_index_by_shift(key: impl Hash, shift: u32) -> usize {
    let mut hasher = rustc_hash::FxHasher::default();
    key.hash(&mut hasher);
    (hasher.finish() >> shift) as usize
}

/// The entry a (shape id, atom or key) pair maps to in a direct-mapped table of `1 << bits`
/// entries: the packed word `shape << 32 | key` times the 64-bit golden-ratio multiplier, its top
/// `bits` bits (Fibonacci hashing: one multiply, every input bit reaches the top bits). Every
/// table keyed by a shape and an atom shares this index, so each site chooses only its size.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn shape_key_index<F: quench_edge::IdFamily>(shape: quench_edge::Id<F>, key: u32, bits: u32) -> usize {
    debug_assert!(bits > 0 && bits < u64::BITS);
    (((shape.raw() as u64) << u32::BITS | key as u64).wrapping_mul(SHAPE_KEY_MULTIPLIER)
        >> (u64::BITS - bits)) as usize
}

/// `shape_key_index`'s odd multiplier: 2^64 over the golden ratio.
const SHAPE_KEY_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

impl<K: Copy + Eq + Hash, V: Copy, const ENTRIES: usize, I: MemoIndex<K>> Default for ShapeMemo<K, V, ENTRIES, I> {
    fn default() -> Self {
        Self {
            entries: DirectMappedTable::default(),
            index: PhantomData,
        }
    }
}

impl<K: Copy + Eq + Hash, V: Copy, const ENTRIES: usize, I: MemoIndex<K>> ShapeMemo<K, V, ENTRIES, I> {
    /// The entry the (shape, key) pair maps to.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn slot(shape: ShapeId, key: &K) -> usize {
        I::index(shape, key, ENTRIES.trailing_zeros())
    }

    /// The memoized answer for `key` in `shape`, if one is recorded.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get(&self, shape: ShapeId, key: K) -> Option<V> {
        match self.entries.get(Self::slot(shape, &key)) {
            Some((recorded, recorded_key, value)) if recorded == shape && recorded_key == key => {
                Some(value)
            }
            _ => None,
        }
    }

    /// Records `value` for `key` in `shape`, replacing the entry its index held, and returns that entry's slot.
    pub(super) fn record(&self, shape: ShapeId, key: K, value: V) -> usize {
        let slot = Self::slot(shape, &key);
        self.entries.set(slot, (shape, key, value));
        slot
    }

    /// Empties `slot`, a slot `record` returned.
    pub(super) fn clear_at(&self, slot: usize) {
        self.entries.clear_at(slot);
    }

    pub(super) fn clear(&self) {
        self.entries.clear();
    }
}

#[cfg(test)]
#[test]
fn retirement_visits_only_written_regions() {
    let table = DirectMappedTable::<u32, 4096>::default();
    table.clear();
    assert!(table.entries.get().is_none());
    table.set(0, 4);
    table.set(63, 7);
    table.set(64, 8);
    table.set(4095, 11);
    let entries = table.entries.get().unwrap();
    assert_eq!(entries.written.get(), 3 | (1 << 63));
    table.clear_at(64);
    table.retain(|&value| value % 2 == 1);
    assert_eq!(table.get(0), None);
    assert_eq!(table.get(63), Some(7));
    assert_eq!(table.get(64), None);
    assert_eq!(table.get(4095), Some(11));
    table.clear();
    assert_eq!(entries.written.get(), 0);
    assert_eq!(table.get(63), None);
    assert_eq!(table.get(4095), None);
    table.clear();
    table.set(4095, 9);
    assert_eq!(entries.written.get(), 1 << 63);
    table.clear();
    assert_eq!(table.get(4095), None);
}

#[cfg(test)]
#[test]
fn every_region_can_be_retired_and_reused() {
    let table = DirectMappedTable::<usize, 1024>::default();
    for stride in [1, 16, 17, 1023] {
        for index in (0..1024).step_by(stride) {
            table.set(index, index);
            assert_eq!(table.get(index), Some(index));
        }
        table.clear();
        assert!((0..1024).all(|index| table.get(index).is_none()));
    }
}
