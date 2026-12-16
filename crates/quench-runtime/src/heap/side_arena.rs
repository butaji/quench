//! Side arenas: where a record's out-of-line parts live, named by id instead of by address.
//!
//! A record never holds a process address. Its out-of-line parts (object extras, array element
//! backings, string code units, collection tables) live in a side arena and the record holds an
//! `ArenaId`. An arena is one `MetadataBudget` range of plain bytes, so a startup image keeps it
//! verbatim and a restore maps the image's pages over the range (`SideArena::map_image`): each page
//! faults in on first touch, copy-on-write, and nothing is decoded.
//!
//! `Relocatable` is the boundary: only a type with no address in it can live in an arena, and the
//! trait is unsafe to implement, so a pointer-holding type cannot slip in.

use super::Heap;
use super::budget::{MetadataBudget, Reserved, TableKind};
use super::image_pages::ImagePages;
use crate::value_vec::{ValueArena, capacity_class};
use quench_edge::{Id, IdFamily};
use std::cell::{Cell, Ref, RefCell};
use std::marker::PhantomData;
use std::ptr::NonNull;

/// A type whose bytes hold no process address: copying them into another process keeps their
/// meaning. Integers, ids and `Value` words (which name heap slots by index) qualify.
///
/// It need not be `Copy`: a record with no address may still be non-`Clone` (`Object`), and its
/// records are moved by byte copy (`ptr::copy_nonoverlapping`), never by `Clone`.
///
/// # Safety
/// The implementor:
/// - holds no pointer, reference, `Box`, `Rc`, `Vec`, function pointer or other address, directly
///   or in a field, and no value that stands for one (a code or index names a table entry, and the
///   table is restored with the image);
/// - has every bit pattern the image can hold be a valid value, so a restore maps the bytes
///   without decoding them;
/// - has no drop glue, so an arena or an image never has to run a destructor on a run. The image
///   functions assert `!needs_drop` for `T`;
/// - has its padding zeroed by its constructors (an explicit pad field where `repr(C)` leaves a
///   gap), so an image never carries uninitialised bytes.
pub(crate) unsafe trait Relocatable: 'static {}

// SAFETY: plain integers hold no address.
unsafe impl Relocatable for u8 {}
// SAFETY: plain integers hold no address.
unsafe impl Relocatable for u16 {}
// SAFETY: plain integers hold no address.
unsafe impl Relocatable for u32 {}
// SAFETY: plain integers hold no address.
unsafe impl Relocatable for u64 {}
// SAFETY: a byte array holds no address, and every byte pattern is a valid `[u8; N]`. This is the
// record type of the Wasm vector space (`V128RecordSpace`).
unsafe impl<const N: usize> Relocatable for [u8; N] {}
// SAFETY: `Value` is one `u64` NaN-box word. Numbers are their own bits, and every heap reference
// is a `TAG_HEAP` word whose payload is a `u32` index into a heap table (`Value::heap`,
// `Value::direct_object`, ...), never a pointer. Every bit pattern is a valid `Value`.
unsafe impl Relocatable for crate::value::Value {}

/// The id that stands for "no part": arenas never hand it out.
pub(crate) const NO_PART: u32 = 0;
/// The elements an arena reserves up front, as address space only (`MAP_NORESERVE`).
const ARENA_WANTED_ELEMENTS: usize = 1 << 32;
/// The fewest elements an arena accepts from a refused reservation.
const ARENA_FLOOR_ELEMENTS: usize = 1 << 16;

/// The id of a run of `T`s in a `SideArena<T>`: its first element's index. `NO_PART` is none.
#[derive(Debug)]
pub(crate) struct ArenaId<T> {
    index: u32,
    of: PhantomData<T>,
}

impl<T> Clone for ArenaId<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ArenaId<T> {}
impl<T> PartialEq for ArenaId<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}
impl<T> Eq for ArenaId<T> {}

impl<T> ArenaId<T> {
    /// The id stored in a record word.
    pub(crate) const fn raw(self) -> u32 {
        self.index
    }
    /// The id a record word holds back; `None` for `NO_PART`.
    pub(crate) const fn from_raw(index: u32) -> Option<Self> {
        if index == NO_PART {
            return None;
        }
        Some(Self { index, of: PhantomData })
    }
}

/// Runs of `T` named by `ArenaId`, in one reserved range. Freed runs go to size classes
/// shared by allocation, release and snapshots. Element 0 is never handed out (`NO_PART`). Allocation
/// and release take `&self`: the growing state sits in cells, and a run's address is fixed by the
/// reservation, so a reader's borrowed run is never invalidated by a later allocation.
pub(crate) struct SideArena<T: Relocatable> {
    /// The range's first element, fixed for the arena's life (`range` never moves).
    base: NonNull<T>,
    range: RefCell<Reserved<T>>,
    /// The elements handed out so far, the first unused index.
    top: Cell<u32>,
    /// Free lists indexed by run class, grown on the first release in a larger class.
    free: RefCell<Vec<Vec<u32>>>,
}

/// Keep the original exact sizes for short runs. Larger ones share the property
/// arena's quarter steps. Only the extent is rounded, never a record's logical length.
const EXACT_LIMIT: usize = 64;
/// Two larger runs could never coexist in the arena's 32-bit index space.
const MAX_CLASS: usize = 1 << (u32::BITS - 1);

struct RunClass {
    /// The free list a run of this class returns to; `None` for a run too large to pool.
    bucket: Option<usize>,
    extent: u32,
}

impl RunClass {
    #[inline]
    fn of(len: u32) -> Self {
        let len = len.max(1);
        if len as usize <= EXACT_LIMIT {
            return Self {
                bucket: Some(len as usize),
                extent: len,
            };
        }
        if len as usize > MAX_CLASS {
            return Self {
                bucket: None,
                extent: len,
            };
        }
        let extent = capacity_class(len as usize);
        Self {
            bucket: Some(Self::bucket(extent)),
            extent: extent as u32,
        }
    }

    #[inline]
    fn bucket(extent: usize) -> usize {
        EXACT_LIMIT + ValueArena::bucket(extent) - ValueArena::bucket(EXACT_LIMIT)
    }

    /// Recover the reserved extent from a snapshot's free list index.
    fn extent(bucket: usize) -> usize {
        if bucket <= EXACT_LIMIT {
            bucket
        } else {
            ValueArena::bucket_capacity(bucket - EXACT_LIMIT + ValueArena::bucket(EXACT_LIMIT))
        }
    }
}

/// The arena id of a run in a run arena (`ElementRun`, `EnvironmentRun`), whose id is the index of its first word.
pub(crate) trait RunId: Copy {
    /// The arena id the run names. A run is never `NO_PART`.
    fn id(self) -> ArenaId<u64>;
}

impl<F: IdFamily> RunId for Id<F> {
    fn id(self) -> ArenaId<u64> {
        ArenaId::from_raw(self.raw()).expect("a run is never NO_PART")
    }
}

/// A run's header, read from the run's first `WORDS` words (`RunRead::header`).
///
/// # Safety
/// The implementor is exactly `WORDS` words long, word-aligned, and every bit pattern of those
/// words is a valid value of it, so a read of a run's first words as the header is sound.
pub(crate) unsafe trait HeaderLayout: Copy {
    /// The words the header takes, ahead of the body.
    const WORDS: usize;
    /// The words of body the header names, after its `WORDS`.
    fn body_words(&self) -> usize;
}

/// The read side of a run arena: one required word read, from which the run's header and body
/// follow. An arena and a round's `ArenaReader<u64>` both read their runs through it, so every
/// header and body read is written once, here. `H` is the run kind's header.
pub(crate) trait RunRead<H: HeaderLayout> {
    /// The `count` words of the run `id` names, from its first word.
    fn run_words_at(&self, id: ArenaId<u64>, count: u32) -> &[u64];

    /// A copy of the run's header.
    fn header(&self, run: impl RunId) -> H {
        let words = self.run_words_at(run.id(), H::WORDS as u32);
        // SAFETY: `H` is `WORDS` words of any bit pattern and word-aligned (`HeaderLayout`), and the
        // slice holds exactly those words.
        unsafe { words.as_ptr().cast::<H>().read() }
    }

    /// The run's body: the words after its header, as many as the header names.
    fn body(&self, run: impl RunId) -> &[u64] {
        let total = H::WORDS + self.header(run).body_words();
        &self.run_words_at(run.id(), total as u32)[H::WORDS..]
    }

    /// The run's body as bytes, from its first value.
    fn value_bytes(&self, run: impl RunId) -> &[u8] {
        let words = self.body(run);
        // SAFETY: the words are initialized `u64`s, viewed here as their bytes.
        unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), size_of_val(words)) }
    }
}

/// A read-only snapshot of a `SideArena<T>` for one stop-the-world round: its base address and
/// the `top` the snapshot saw. It is `Copy`, so workers share it, and it never writes.
pub(crate) struct ArenaReader<T: Relocatable> {
    base: *const T,
    top: u32,
    _of: PhantomData<T>,
}

impl<T: Relocatable> Clone for ArenaReader<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Relocatable> Copy for ArenaReader<T> {}

// SAFETY: the reader is a base address and a count, with no interior mutability. The range is
// reserved once and never moves, so the base is valid on every thread. Readers exist only while
// the mutator is stopped (a round's view, or a sweep's workers): no writer runs and no element
// is handed out or freed, so a shared read of a run races with nothing.
unsafe impl<T: Relocatable> Send for ArenaReader<T> {}
// SAFETY: as for `Send` above; the runs a reader names are only read while it lives.
unsafe impl<T: Relocatable> Sync for ArenaReader<T> {}

impl<T: Relocatable> ArenaReader<T> {
    /// The run of `len` elements at `id`, as the snapshot saw it.
    pub(crate) fn run(&self, id: ArenaId<T>, len: u32) -> &[T] {
        debug_assert!(id.index as u64 + len as u64 <= self.top as u64);
        // SAFETY: the snapshot's `top` bounds a run the arena grew, and the range never moves;
        // `T: Relocatable` makes any bytes valid. Nothing writes the run while the reader lives.
        unsafe { std::slice::from_raw_parts(self.base.add(id.index as usize), len as usize) }
    }

    /// The run `raw` names, `len` elements; empty where no run is held (`NO_PART`).
    pub(crate) fn run_raw(&self, raw: u32, len: u32) -> &[T] {
        match ArenaId::from_raw(raw) {
            Some(id) => self.run(id, len),
            None => &[],
        }
    }
}

impl<H: HeaderLayout> RunRead<H> for ArenaReader<u64> {
    fn run_words_at(&self, id: ArenaId<u64>, count: u32) -> &[u64] {
        self.run(id, count)
    }
}

impl<T: Relocatable> SideArena<T> {
    /// A read-only snapshot of the arena for a round's workers (`ArenaReader`).
    pub(crate) fn reader(&self) -> ArenaReader<T> {
        ArenaReader { base: self.base.as_ptr().cast_const(), top: self.top.get(), _of: PhantomData }
    }

    /// A new arena, or `None` where the system refuses even the floor reservation.
    pub(crate) fn new() -> Option<Self> {
        let range = MetadataBudget::reserve(TableKind::SideArena, ARENA_WANTED_ELEMENTS, ARENA_FLOOR_ELEMENTS)?;
        Some(Self {
            base: range.base(),
            range: RefCell::new(range),
            top: Cell::new(1),
            free: RefCell::default(),
        })
    }

    /// The address of the arena's first element, which a native reader adds a run's index to.
    #[inline]
    pub(crate) fn base_addr(&self) -> usize {
        self.base.as_ptr() as usize
    }

    /// Hands out a run of `len` elements, zeroed when fresh. `None` past the range.
    pub(crate) fn alloc(&self, len: u32) -> Option<ArenaId<T>> {
        let class = RunClass::of(len);
        let reused = class
            .bucket
            .and_then(|bucket| self.free.borrow_mut().get_mut(bucket).and_then(Vec::pop));
        if let Some(index) = reused {
            return ArenaId::from_raw(index);
        }
        let index = self.top.get();
        let end = index.checked_add(class.extent)?;
        self.range.borrow_mut().grow_to(end as usize)?;
        self.top.set(end);
        ArenaId::from_raw(index)
    }

    /// Returns the run `raw` names, `len` elements, for reuse; nothing for `NO_PART`.
    pub(crate) fn release_raw(&self, raw: u32, len: u32) {
        if let Some(id) = ArenaId::from_raw(raw) {
            self.release(id, len);
        }
    }

    /// Returns a run of `len` elements for reuse.
    pub(crate) fn release(&self, id: ArenaId<T>, len: u32) {
        let class = RunClass::of(len);
        let Some(bucket) = class.bucket else {
            if id.index + class.extent == self.top.get() {
                self.top.set(id.index);
            }
            return;
        };
        let mut free = self.free.borrow_mut();
        if free.len() <= bucket {
            free.resize_with(bucket + 1, Vec::new);
        }
        free[bucket].push(id.index);
    }

    /// The arena's first element's address, fixed for the arena's life (its range is reserved once).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn base_ptr(&self) -> *const T {
        self.base.as_ptr()
    }

    /// The run `raw` names, `len` elements; empty where no run is held (`NO_PART`).
    pub(crate) fn run_raw(&self, raw: u32, len: u32) -> &[T] {
        match ArenaId::from_raw(raw) {
            Some(id) => self.run(id, len),
            None => &[],
        }
    }

    /// The run `raw` names, `len` elements, writable; empty where no run is held (`NO_PART`).
    pub(crate) fn run_raw_mut(&mut self, raw: u32, len: u32) -> &mut [T] {
        match ArenaId::from_raw(raw) {
            Some(id) => self.run_mut(id, len),
            None => &mut [],
        }
    }

    /// Copies `src` into the run of `id`, which `alloc` just handed out and no slice names yet.
    pub(crate) fn write_fresh(&self, id: ArenaId<T>, src: &[T]) {
        let len = src.len();
        debug_assert!(id.index as usize + len <= self.top.get() as usize);
        // SAFETY: the run lies in the reserved range (`alloc` grew it), and it is fresh: no borrow
        // of it exists, so the copy overlaps no live slice; `src` is not inside a fresh run.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), self.base.as_ptr().add(id.index as usize), len) };
    }

    /// The run of `len` elements at `id`.
    pub(crate) fn run(&self, id: ArenaId<T>, len: u32) -> &[T] {
        debug_assert!(id.index + len <= self.top.get());
        // SAFETY: `alloc` grew the range past `id + len`; `T: Relocatable` makes any bytes valid.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr().add(id.index as usize), len as usize) }
    }

    /// The run of `len` elements at `id`, writable.
    pub(crate) fn run_mut(&mut self, id: ArenaId<T>, len: u32) -> &mut [T] {
        debug_assert!(id.index + len <= self.top.get());
        // SAFETY: as `run`; `&mut self` makes the borrow unique.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr().add(id.index as usize), len as usize) }
    }

    /// The arena's used bytes, which a startup image keeps verbatim, and its free lists.
    pub(crate) fn image(&self) -> (&[u8], Ref<'_, Vec<Vec<u32>>>) {
        const { assert!(!std::mem::needs_drop::<T>()) };
        let bytes = self.top.get() as usize * size_of::<T>();
        // SAFETY: the first `top` elements are grown; `T: Relocatable` has no padding-borne address.
        let used = unsafe { std::slice::from_raw_parts(self.base.as_ptr().cast::<u8>(), bytes) };
        (used, self.free.borrow())
    }

    /// Restores the arena from an image: maps `pages` over the range, private and copy-on-write
    /// (`super::image_pages`), so each page faults in on its first touch. Nothing is decoded.
    /// `None` where the image is not whole elements, its free lists do not fit it, or the range
    /// refuses it.
    pub(crate) fn map_image(&mut self, pages: ImagePages<'_>, free: Vec<Vec<u32>>) -> Option<()> {
        const { assert!(!std::mem::needs_drop::<T>()) };
        let count = pages.len() / size_of::<T>();
        let whole = pages.len().is_multiple_of(size_of::<T>()) && count >= 1;
        if !whole || !free_lists_fit(&free, count) {
            return None;
        }
        self.range.get_mut().grow_to(count)?;
        pages.map_over(self.base.as_ptr().cast::<u8>())?;
        self.top.set(u32::try_from(count).ok()?);
        *self.free.get_mut() = free;
        Some(())
    }
}

/// `Default` for an arena built by `new() -> Option<Self>`: the default panics with its message
/// where the system refuses the arena's range.
macro_rules! default_from_new {
    ($($arena:ty => $message:literal),* $(,)?) => {
        $(
            impl Default for $arena {
                fn default() -> Self {
                    Self::new().expect($message)
                }
            }
        )*
    };
}
pub(crate) use default_from_new;

/// A restored run must have space for the largest request its class admits.
fn free_lists_fit(free: &[Vec<u32>], count: usize) -> bool {
    if free.len() > RunClass::bucket(MAX_CLASS) + 1
        || free.first().is_some_and(|list| !list.is_empty())
    {
        return false;
    }
    free.iter().enumerate().all(|(bucket, list)| {
        let extent = RunClass::extent(bucket);
        list.iter().all(|&index| {
            index != NO_PART && (index as usize).checked_add(extent).is_some_and(|end| end <= count)
        })
    })
}

#[cfg(test)]
mod tests;

/// The kinds of side arena a heap holds. A snapshot names each arena's section by its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArenaKind {
    /// The string record space's records, verbatim (`RecordSpace::image_bytes`, `records::image`).
    StringRecords,
    /// The object record space's records, verbatim (`records::image`).
    ObjectRecords,
    /// The array record space's records, verbatim (`records::image`).
    ArrayRecords,
    /// The function record space's records, verbatim (`records::image`).
    FunctionRecords,
    /// The collection record space's records, verbatim (`records::image`).
    CollectionRecords,
    /// The promise record space's records, verbatim (`records::image`).
    PromiseRecords,
    /// The iterator record space's records, verbatim (`records::image`).
    IteratorRecords,
    /// The symbol record space's records, verbatim (`records::image`).
    SymbolRecords,
    /// The environment record space's records, verbatim (`records::image`): each holds ids only.
    EnvironmentRecords,
    /// The small string record space's records, verbatim (`records::image`): each names its
    /// text's run in the Latin-1 arena.
    SmallStringRecords,
    /// Object extras: the out-of-line parts of an object record.
    Extras,
    /// Environment slot runs: each environment record's slots, with its header and link.
    EnvironmentRuns,
    /// Array element backings.
    Elements,
    /// String code units: the Latin-1 (one byte per unit) run of a flat string.
    Strings,
    /// String code units past U+00FF: the wide run of a flat string.
    WideStrings,
    /// Collection table keys.
    CollectionKeys,
    /// Collection table values of a Map.
    CollectionValues,
    /// Collection table folded hashes.
    CollectionHashes,
    /// Collection open-addressed index tags.
    CollectionIndexTags,
    /// Collection open-addressed index slots.
    CollectionIndexSlots,
    /// Collection live iterator cursors.
    CollectionIterators,
}

/// A side arena as a snapshot sees it: its used bytes and free lists out, and a section back in.
pub(crate) trait ArenaImage {
    /// The used bytes, which a snapshot writes verbatim, and the free lists.
    fn used_image(&self) -> (&[u8], Ref<'_, Vec<Vec<u32>>>);
    /// Restores the arena from a section and its free lists (`SideArena::map_image`).
    fn restore_image(&mut self, pages: ImagePages<'_>, free: Vec<Vec<u32>>) -> Option<()>;
}

impl<T: Relocatable> ArenaImage for SideArena<T> {
    fn used_image(&self) -> (&[u8], Ref<'_, Vec<Vec<u32>>>) {
        self.image()
    }

    fn restore_image(&mut self, pages: ImagePages<'_>, free: Vec<Vec<u32>>) -> Option<()> {
        self.map_image(pages, free)
    }
}

impl Heap {
    /// Every side arena of the heap, with its kind, for the snapshot writer. Each arena that
    /// joins adds its entry to this list and to `side_arenas_mut`.
    pub(crate) fn side_arenas(&self) -> impl Iterator<Item = (ArenaKind, &dyn ArenaImage)> {
        let arenas: [(ArenaKind, &dyn ArenaImage); 5] = [
            (ArenaKind::Strings, &self.string_arenas.latin1),
            (ArenaKind::WideStrings, &self.string_arenas.wide),
            (ArenaKind::Elements, &self.element_arena.words),
            (ArenaKind::Extras, &self.extras_arena.records),
            (ArenaKind::EnvironmentRuns, &self.environment_runs.words),
        ];
        arenas.into_iter().chain(self.collection_arenas.kinds())
    }

    /// Every side arena of the heap, with its kind, for a restore to map sections into.
    pub(crate) fn side_arenas_mut(
        &mut self,
    ) -> impl Iterator<Item = (ArenaKind, &mut dyn ArenaImage)> {
        let arenas: [(ArenaKind, &mut dyn ArenaImage); 5] = [
            (ArenaKind::Strings, &mut self.string_arenas.latin1),
            (ArenaKind::WideStrings, &mut self.string_arenas.wide),
            (ArenaKind::Elements, &mut self.element_arena.words),
            (ArenaKind::Extras, &mut self.extras_arena.records),
            (ArenaKind::EnvironmentRuns, &mut self.environment_runs.words),
        ];
        arenas.into_iter().chain(self.collection_arenas.kinds_mut())
    }
}
