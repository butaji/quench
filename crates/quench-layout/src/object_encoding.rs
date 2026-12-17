// The object, array and record words generated code reads: the storage forms and integrity bits of an
// object's auxiliary word, the extras and narrow-run tags of its payload word, the prototype index ranges,
// the array header's capacity bits and the record block's mark words. The encoding and its atomic access use
// `core` alone. ONE source: `value_vec`, `heap::cell`, `heap::records` and
// `heap::array_elements` re-export these, and `staged/layout_offsets.rs` derives the stencil's layouts from them.
use core::sync::atomic::{AtomicU64, Ordering};

/// The auxiliary word's storage position (`value_vec::START_MASK`): the bits below the flags.
pub const START_MASK: u32 = 0x3fff_ffff;
/// Meta bit of an object that is not extensible (`value_vec::NON_EXTENSIBLE`).
pub const NON_EXTENSIBLE: u32 = 1 << 30;
/// Meta bit of a frozen object (`value_vec::FROZEN`).
pub const FROZEN: u32 = 1 << 31;
/// The auxiliary bit of dictionary storage (`value_vec::DICTIONARY_STORAGE`).
pub const DICTIONARY_STORAGE: u32 = 1 << 31;
/// An object whose property access is not the ordinary one its shape describes: set once, never cleared
/// (`value_vec::EXOTIC_ACCESS`).
pub const EXOTIC_ACCESS: u32 = 1 << 30;
/// An object record's storage form, kept in its auxiliary word beside the shape: its values are inline
/// (`value_vec::INLINE_FORM`), behind extras (`EXTRAS_FORM`), or in a narrow run (`NARROW_FORM`).
pub const INLINE_FORM: u32 = 1 << 29;
pub const EXTRAS_FORM: u32 = 1 << 28;
pub const NARROW_FORM: u32 = 1 << 27;
/// An object whose values code holds as constants (`value_vec::CONSTANT_FORM`).
pub const CONSTANT_FORM: u32 = 1 << 25;
/// The auxiliary bit above `CONSTANT_FORM` that no shape reaches (`value_vec::SHAPE_LIMIT_BITS`):
/// an array's `Origin::One`.
pub const SHAPE_LIMIT_BIT: u32 = 1 << 26;
/// The auxiliary bits a field cache entry's recorded shape leaves out (`Object::exact_shape`): the
/// storage form, the constant mark and the bit above the shapes. A read through an entry compares
/// the word without them, so an object whose values code holds as constants still reads through
/// its entries; a store compares the word with the mark, so it misses such an object and leaves to
/// the VM, whose store clears the mark.
pub const ENTRY_UNSHAPED_BITS: u32 =
    INLINE_FORM | EXTRAS_FORM | NARROW_FORM | CONSTANT_FORM | SHAPE_LIMIT_BIT;
/// The auxiliary word's meta bits of an object that is not extensible or is frozen.
pub const VALUE_VEC_INTEGRITY_BITS: u32 = NON_EXTENSIBLE | FROZEN;
/// The meta bit of a frozen array's elements (`value_vec::VALUE_VEC_FROZEN`).
pub const VALUE_VEC_FROZEN: u32 = FROZEN;
/// The extras head's element fact of an index-keyed descriptor (`ElementFacts::INDEXED_DESCRIPTORS`).
pub const INDEXED_DESCRIPTORS_FACT: u8 = 1 << 0;
/// The extras head's element fact of an object used as a prototype (`ElementFacts::PROTOTYPE`).
pub const PROTOTYPE_FACT: u8 = 1 << 4;
/// The extras head's element fact of an object whose values the dependency registry has
/// readers of (a prototype's inheritors, a read global object's code): a store to it notes the
/// write (`Object::note_value_write`), which a staged store does not (`ElementFacts::OBSERVED_VALUES`).
pub const OBSERVED_VALUES_FACT: u8 = 1 << 5;
/// Properties an object keeps in its record (`value_vec::INLINE_PROPERTY_COUNT`).
pub const INLINE_PROPERTY_COUNT: usize = 2;

/// The meta bit of an array record (`heap::cell::OBJECT_ARRAY`).
pub const OBJECT_ARRAY: u32 = 1 << 28;
/// The meta bit of an object whose values are inline (`heap::cell::OBJECT_INLINE_STORAGE`).
pub const OBJECT_INLINE_STORAGE: u32 = 1 << 29;
/// The payload word's tag of an object with extras (`heap::cell::EXTRAS_TAG`), and its mask.
pub const EXTRAS_TAG: u64 = 0x7fff_0000_0000_0000;
pub const EXTRAS_TAG_MASK: u64 = 0xffff_0000_0000_0000;
/// The payload word's bit of a narrow run (`heap::cell::NARROW_RUN_TAG`): one unit past the start.
pub const NARROW_RUN_TAG: u64 = 1 << u32::BITS;

/// The prototype index bits of an object's meta word (`heap::cell::PROTO_INDEX_BITS`).
pub const PROTO_INDEX_BITS: u32 = (1 << 28) - 1;
/// The object records a heap holds, by legacy slot (`heap::cell::MAX_HEAP_CELLS`).
pub const MAX_HEAP_CELLS: usize = 1 << 27;
/// The prototype links one record family's window holds (`heap::cell::*_PROTO_WINDOW`). A record
/// space grows past its window (the capacities below); a record past it that becomes a prototype
/// takes an overflow link (`heap::prototypes`).
pub const PROTO_RECORD_WINDOW: usize = 1 << 24;
/// The prototype index of the first object record, and of each family's window after it.
pub const PROTO_OBJECT_RECORD_BASE: u32 = MAX_HEAP_CELLS as u32;
pub const PROTO_ARRAY_RECORD_BASE: u32 =
    PROTO_OBJECT_RECORD_BASE + PROTO_RECORD_WINDOW as u32;
/// The records each record space holds (`heap::records`), the one source the heap's spaces and the
/// layouts generated code reads (`layout_offsets`) take. The spaces reserve address space only
/// (`MAP_NORESERVE`), so a large capacity costs no memory until records are used. Every capacity is
/// a power of two and a multiple of `RECORDS_PER_BLOCK`.
pub const OBJECT_RECORD_CAPACITY: usize = 1 << 30;
pub const ARRAY_RECORD_CAPACITY: usize = 1 << 30;
pub const FUNCTION_RECORD_CAPACITY: usize = 1 << 30;
pub const PROMISE_RECORD_CAPACITY: usize = 1 << 28;
pub const ITERATOR_RECORD_CAPACITY: usize = 1 << 28;
pub const COLLECTION_RECORD_CAPACITY: usize = 1 << 28;
/// Await states and Wasm vectors are never prototypes.
pub const AWAIT_RECORD_CAPACITY: usize = 1 << 28;
pub const V128_RECORD_CAPACITY: usize = 1 << 28;
/// Wasm GC objects: records whose head holds the payload's address and length (`record_heads::WasmGcHead`).
pub const WASM_GC_RECORD_CAPACITY: usize = 1 << 28;

/// Where an object record keeps its `meta` word: the layout's entry holds `auxiliary` low and `meta` high.
pub const META_OFFSET: usize = size_of::<u32>();

/// The dense backing's capacity word: its `BIASED` and `KEEP_WIDE` allocator flags; the rest counts values
/// (`heap::array_elements`).
pub const BIASED: u32 = 1 << 31;
pub const KEEP_WIDE: u32 = 1 << 30;
pub const HEADER_CAPACITY_MASK: u32 = !(BIASED | KEEP_WIDE);

/// The records of one block of a record space, and the bits of one occupancy word.
pub const RECORDS_PER_BLOCK: usize = 1_024;
pub const OCCUPANCY_WORD_BITS: usize = u64::BITS as usize;
/// The words of each of a block's bit sets.
pub const BLOCK_WORDS: usize = RECORDS_PER_BLOCK / OCCUPANCY_WORD_BITS;

/// A record block's four bit sets, in the order native code reads them (`marked` at `NATIVE_RECORD_MARK_OFFSET`).
#[repr(C)]
pub struct RecordBlock {
    pub occupied: [u64; BLOCK_WORDS],
    pub marked: [AtomicU64; BLOCK_WORDS],
    /// Young records that survived one minor collection (`PromotionAge::Second`): unmarked,
    /// swept by the next minor collection, which frees or promotes them.
    pub aged: [u64; BLOCK_WORDS],
    /// Freed ids no allocation takes until `RecordSpace::release_withheld`
    /// (`RecordSpace::withhold`).
    pub withheld: [u64; BLOCK_WORDS],
}

impl RecordBlock {
    #[inline]
    pub fn new() -> Self {
        Self {
            occupied: [0; BLOCK_WORDS],
            withheld: [0; BLOCK_WORDS],
            marked: core::array::from_fn(|_| AtomicU64::new(0)),
            aged: [0; BLOCK_WORDS],
        }
    }

    /// Whether any id of this block is occupied or withheld.
    #[inline]
    pub fn in_use(&self) -> bool {
        self.occupied
            .iter()
            .chain(self.withheld.iter())
            .any(|&word| word != 0)
    }

    #[inline(always)]
    pub fn claim(&mut self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << bit;
        let word = &mut self.occupied[word_index];
        if *word & mask != 0 {
            return false;
        }
        *word |= mask;
        true
    }

    #[inline(always)]
    pub fn is_occupied(&self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        self.occupied[word_index] & (1_u64 << bit) != 0
    }

    /// The occupancy bits of record indices `from..to` of this block, word by word: the masks
    /// of one occupancy word at a time. `set` occupies them (none may be occupied yet), else frees them.
    pub fn set_occupancy_range(&mut self, from: usize, to: usize, set: bool) {
        let mut index = from;
        while index < to {
            let word_index = index / OCCUPANCY_WORD_BITS;
            let word_end = ((word_index + 1) * OCCUPANCY_WORD_BITS).min(to);
            let span = word_end - index;
            let mask = (u64::MAX >> (OCCUPANCY_WORD_BITS - span)) << (index % OCCUPANCY_WORD_BITS);
            let word = &mut self.occupied[word_index];
            if set {
                debug_assert_eq!(*word & mask, 0, "a cursor run's ids are unoccupied");
                *word |= mask;
            } else {
                *word &= !mask;
            }
            index = word_end;
        }
    }

    pub fn release(&mut self, index: usize) {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        debug_assert!(self.is_occupied(index));
        self.occupied[word_index] &= !(1_u64 << bit);
    }

    /// Sets record `index`'s mark bit when the bit is clear: `true` for the one caller that set
    /// it. The caller checks occupancy (`mark_in`).
    #[inline(always)]
    pub fn mark_if_new(&self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << (index % OCCUPANCY_WORD_BITS);
        debug_assert!(self.occupied[word_index] & mask != 0);
        mark_word_if_new(&self.marked[word_index], mask)
    }

    #[inline]
    pub fn is_marked(&self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        self.marked[word_index].load(Ordering::Relaxed) & (1_u64 << bit) != 0
    }
}

impl Default for RecordBlock {
    fn default() -> Self {
        Self::new()
    }
}

/// Atomically claim a single mark bit. Marking records visitation only, not payload publication.
#[inline(always)]
pub fn mark_word_if_new(word: &AtomicU64, mask: u64) -> bool {
    if word.load(Ordering::Relaxed) & mask != 0 {
        return false;
    }
    word.fetch_or(mask, Ordering::Relaxed) & mask == 0
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_marks_have_one_winner_per_bit_across_workers() {
        let mut block = RecordBlock::new();
        let start = OCCUPANCY_WORD_BITS - 1;
        let end = start + 3;
        block.set_occupancy_range(start, end, true);
        let wins = std::thread::scope(|scope| {
            let block = &block;
            let workers: Vec<_> = (0..4)
                .map(|_| scope.spawn(move || (start..end).filter(|&i| block.mark_if_new(i)).count()))
                .collect();
            workers.into_iter().map(|worker| worker.join().unwrap()).sum::<usize>()
        });
        assert_eq!(wins, end - start);
        assert!((start..end).all(|i| block.is_marked(i)));
        assert!(!block.is_marked(start - 1));
        assert!(!block.is_marked(end));
    }

    #[test]
    fn native_mark_words_follow_occupancy_without_padding() {
        let bytes = core::mem::size_of::<[u64; BLOCK_WORDS]>();
        assert_eq!(core::mem::offset_of!(RecordBlock, marked), bytes);
        assert_eq!(core::mem::size_of::<RecordBlock>(), 4 * bytes);
    }
}
