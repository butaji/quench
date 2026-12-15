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

/// Index bits of the direct-mapped shape memos. Memory-first (TOD-123): 1024 entries, a quarter
/// of the 4096 sized for the Node HTTP stack's working set.
const SHAPE_MEMO_BITS: u32 = 10;
/// Entries of a `SHAPE_MEMO_BITS` memo.
const SHAPE_MEMO_ENTRIES: usize = 1 << SHAPE_MEMO_BITS;

/// The entries of a direct-mapped table of a length its caller names on each record (a power of
/// two above one), allocated on the first record. A memo a program never records into costs no
/// memory: built at VM construction, the memos cost every run 48 to 254 KiB of peak RSS on V8-v7
/// whether or not it used private names, symbol keys or enumeration. The entries are fresh zero
/// pages (`site_table::storage`) whose zero bits are empty entries, so only a page an entry was
/// recorded on becomes resident: writing every entry empty had made the whole table resident at
/// its first record (the symbol-load proofs' 224 KiB on every V8-v7 row).
pub(super) struct MappedTable<T: Copy> {
    entries: OnceCell<ZeroedEntries<Entry<T>>>,
}

/// A `MappedTable` of `ENTRIES` entries, the table's size known at its type.
pub(super) struct DirectMappedTable<T: Copy, const ENTRIES: usize> {
    table: MappedTable<T>,
}

/// One entry: empty while `full` is false, which is its zero bits.
struct Entry<T: Copy> {
    full: Cell<bool>,
    value: Cell<MaybeUninit<T>>,
}

/// A table's `len` entries of `E`, and optionally one `U` word beside each entry, in a zeroed
/// mapping it owns. The words follow the entries in the same mapping. Zero bits are a valid
/// empty entry and word.
pub(super) struct ZeroedEntries<E, U = ()> {
    base: NonNull<E>,
    len: usize,
    words: PhantomData<U>,
}

impl<E, U> ZeroedEntries<E, U> {
    fn bytes(len: usize) -> usize {
        (len * (size_of::<E>() + size_of::<U>()))
            .next_multiple_of(super::site_table::MAPPING_GRANULE_BYTES)
    }

    pub(super) fn new(len: usize) -> Self {
        const {
            assert!(
                align_of::<E>() <= super::site_table::MAPPING_GRANULE_BYTES
                    && align_of::<U>() <= super::site_table::MAPPING_GRANULE_BYTES
            )
        };
        let base = super::site_table::storage::map_zeroed(Self::bytes(len)).cast();
        Self {
            base,
            len,
            words: PhantomData,
        }
    }

    #[inline(always)]
    pub(super) fn base(&self) -> NonNull<E> {
        self.base
    }

    #[inline(always)]
    pub(super) fn entries(&self) -> &[E] {
        // SAFETY: the mapping holds `len` entries, and zero bits are a valid (empty) entry.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len) }
    }

    /// The entry at `index`, which the caller keeps below `len`.
    #[inline(always)]
    pub(super) fn at(&self, index: usize) -> &E {
        debug_assert!(index < self.len);
        // SAFETY: `index` is below the mapping's entry count.
        unsafe { &*self.base.as_ptr().add(index) }
    }

    /// The word of entry `index` of a table of `LEN` entries, beside the entries in the same
    /// mapping. `LEN` is the table's `len` as a compile-time constant, so the word's offset is
    /// not a runtime load.
    #[inline(always)]
    pub(super) fn word_of<const LEN: usize>(&self, index: usize) -> &U {
        debug_assert!(LEN == self.len && index < LEN);
        // SAFETY: the words follow the `LEN` entries in the mapping, and `index` is below `LEN`.
        unsafe { &*self.base.as_ptr().add(LEN).cast::<U>().add(index) }
    }
}

impl<E, U> Drop for ZeroedEntries<E, U> {
    fn drop(&mut self) {
        // SAFETY: the mapping is this table's, and nothing reads it after the drop.
        unsafe { super::site_table::storage::unmap(self.base.cast(), Self::bytes(self.len)) };
    }
}

// SAFETY: the entries own their mapping as a `Box` owns its slice.
unsafe impl<E: Send, U: Send> Send for ZeroedEntries<E, U> {}

impl<T: Copy> Default for MappedTable<T> {
    fn default() -> Self {
        Self {
            entries: OnceCell::new(),
        }
    }
}

impl<T: Copy> MappedTable<T> {
    /// The entry at `index`, if one was recorded since the last clear.
    #[inline(always)]
    pub(super) fn get(&self, index: usize) -> Option<T> {
        let entry = &self.entries.get()?.entries()[index];
        // SAFETY: a full entry holds the value `set` wrote.
        entry
            .full
            .get()
            .then(|| unsafe { entry.value.get().assume_init() })
    }

    /// Records `value` at `index` of a table of `len` entries, replacing what the entry held.
    #[inline(always)]
    pub(super) fn set(&self, index: usize, value: T, len: usize) {
        let entries = match self.entries.get() {
            Some(entries) => entries,
            None => self.allocate(len),
        };
        let entry = &entries.entries()[index];
        entry.value.set(MaybeUninit::new(value));
        entry.full.set(true);
    }

    /// The first record's allocation, kept out of line so the record and probe paths that
    /// inline `set` and `get` stay as small as the eager table's: inlined, it cost DeltaBlue
    /// `--jit` about 8%.
    #[cold]
    #[inline(never)]
    fn allocate(&self, len: usize) -> &ZeroedEntries<Entry<T>> {
        debug_assert!(len.is_power_of_two() && len > 1);
        self.entries.get_or_init(|| ZeroedEntries::new(len))
    }

    /// Empties the entry at `index`, a slot `set` recorded.
    #[inline(always)]
    pub(super) fn clear_at(&self, index: usize) {
        if let Some(entries) = self.entries.get() {
            entries.at(index).full.set(false);
        }
    }

    pub(super) fn clear(&self) {
        self.retain(|_| false);
    }

    /// Keeps the recorded entries `keep` accepts and empties the rest.
    pub(super) fn retain(&self, keep: impl Fn(&T) -> bool) {
        for entry in self
            .entries
            .get()
            .into_iter()
            .flat_map(ZeroedEntries::entries)
        {
            // SAFETY: a full entry holds the value `set` wrote.
            if entry.full.get() && !keep(&unsafe { entry.value.get().assume_init() }) {
                entry.full.set(false);
            }
        }
    }
}

impl<T: Copy, const ENTRIES: usize> Default for DirectMappedTable<T, ENTRIES> {
    fn default() -> Self {
        Self {
            table: MappedTable::default(),
        }
    }
}

impl<T: Copy, const ENTRIES: usize> DirectMappedTable<T, ENTRIES> {
    const POWER_OF_TWO: () = assert!(ENTRIES.is_power_of_two() && ENTRIES > 1);

    /// The entry at `index`, if one was recorded since the last clear.
    #[inline(always)]
    pub(super) fn get(&self, index: usize) -> Option<T> {
        self.table.get(index)
    }

    /// Records `value` at `index`, replacing what the entry held.
    #[inline(always)]
    pub(super) fn set(&self, index: usize, value: T) {
        let () = Self::POWER_OF_TWO;
        self.table.set(index, value, ENTRIES);
    }

    pub(super) fn clear(&self) {
        self.table.clear();
    }

    /// Keeps the recorded entries `keep` accepts and empties the rest.
    pub(super) fn retain(&self, keep: impl Fn(&T) -> bool) {
        self.table.retain(keep);
    }
}

/// One question kind about shapes: `K` names what is asked of a shape, `V` is the answer. Its `1 << BITS` entries are
/// placed by `I`'s index of the (shape, key) pair (`MemoIndex`).
pub(super) struct ShapeMemo<K: Copy + Eq + Hash, V: Copy, const BITS: u32, I: MemoIndex<K> = DirectMapped> {
    entries: MappedTable<(ShapeId, K, V)>,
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
    #[inline(always)]
    fn index(shape: ShapeId, key: &K, bits: u32) -> usize {
        direct_mapped_index((shape, key), 1 << bits)
    }
}

/// The Fibonacci hash of a shape and an atom (`shape_key_index`), the megamorphic stub cache's index.
pub(super) struct ShapeKeyIndex;

impl MemoIndex<super::Atom> for ShapeKeyIndex {
    #[inline(always)]
    fn index(shape: ShapeId, key: &super::Atom, bits: u32) -> usize {
        shape_key_index(shape, key.raw(), bits)
    }
}

/// The slot a property key has in a shape, or `None` for its absence.
pub(super) type ShapeSlotMemo = ShapeMemo<super::property_key::PropertyKey, Option<u32>, SHAPE_MEMO_BITS>; // AUDIT(TOD-2538 #68) open work order (do it, then delete this comment; never delete it unfixed): build each shape's slot index at shape creation from the parent shape's index, then delete this memo and its use in vm.rs.
/// The attributes a slot has in a shape, as its transition chain gives them.
pub(super) type ShapeAttributeMemo = ShapeMemo<u32, Option<super::ShapeAttributes>, SHAPE_MEMO_BITS>;
/// The shape an empty object of a shape reaches by a plain copy (`Vm::copy_plain_properties`)
/// of a source of the keyed shape: its enumerable data properties added in order.
pub(super) type PlainCopyShapeMemo = ShapeMemo<ShapeId, ShapeId, SHAPE_MEMO_BITS>;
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
    #[inline(always)]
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
#[inline(always)]
pub(super) fn direct_mapped_index(key: impl Hash, entries: usize) -> usize {
    debug_assert!(entries.is_power_of_two() && entries > 1);
    direct_mapped_index_by_shift(key, direct_mapped_shift(entries))
}

/// The shift that keeps the top bits of a hash naming one of `entries`
/// (`direct_mapped_index`), for a table that derives it once for its size.
#[inline(always)]
pub(super) const fn direct_mapped_shift(entries: usize) -> u32 {
    u64::BITS - entries.trailing_zeros()
}

/// `direct_mapped_index` of a table whose size `shift` names (`direct_mapped_shift`).
#[inline(always)]
pub fn direct_mapped_index_by_shift(key: impl Hash, shift: u32) -> usize {
    let mut hasher = rustc_hash::FxHasher::default();
    key.hash(&mut hasher);
    (hasher.finish() >> shift) as usize
}

/// The entry a (shape id, atom or key) pair maps to in a direct-mapped table of `1 << bits`
/// entries: the packed word `shape << 32 | key` times the 64-bit golden-ratio multiplier, its top
/// `bits` bits (Fibonacci hashing: one multiply, every input bit reaches the top bits). Every
/// table keyed by a shape and an atom shares this index, so each site chooses only its size.
#[inline(always)]
pub(crate) const fn shape_key_index<F: quench_edge::IdFamily>(shape: quench_edge::Id<F>, key: u32, bits: u32) -> usize {
    debug_assert!(bits > 0 && bits < u64::BITS);
    (((shape.raw() as u64) << u32::BITS | key as u64).wrapping_mul(SHAPE_KEY_MULTIPLIER)
        >> (u64::BITS - bits)) as usize
}

/// `shape_key_index`'s odd multiplier: 2^64 over the golden ratio.
const SHAPE_KEY_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

impl<K: Copy + Eq + Hash, V: Copy, const BITS: u32, I: MemoIndex<K>> Default for ShapeMemo<K, V, BITS, I> {
    fn default() -> Self {
        Self {
            entries: MappedTable::default(),
            index: PhantomData,
        }
    }
}

impl<K: Copy + Eq + Hash, V: Copy, const BITS: u32, I: MemoIndex<K>> ShapeMemo<K, V, BITS, I> {
    /// The memoized answer for `key` in `shape`, if one is recorded.
    #[inline(always)]
    pub(super) fn get(&self, shape: ShapeId, key: K) -> Option<V> {
        match self.entries.get(I::index(shape, &key, BITS)) {
            Some((recorded, recorded_key, value)) if recorded == shape && recorded_key == key => {
                Some(value)
            }
            _ => None,
        }
    }

    /// Records `value` for `key` in `shape`, replacing the entry its index held, and returns that entry's slot.
    pub(super) fn record(&self, shape: ShapeId, key: K, value: V) -> usize {
        let slot = I::index(shape, &key, BITS);
        self.entries.set(slot, (shape, key, value), 1 << BITS);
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
