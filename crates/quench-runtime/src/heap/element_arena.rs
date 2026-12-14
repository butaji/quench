//! Array element backings in a side arena: one run per backing, its header words then its elements.
//! A backing is named by an `ElementRun` (the run's first word in the arena), not by an address,
//! so a record can hold it as a `u32` and a startup image keeps it verbatim.
//!
//! The header is `RunHeader`: five `u32` fields in three words (`ELEMENT_RUN_HEADER_WORDS`), the
//! four owner, length, capacity and others fields and the front room. Its owner count lives in the run's own header words, so `retain` and
//! `release` change the count where the stencils will read it. The two empty backings are fixed
//! runs (`EMPTY_RUN`, `EMPTY_ONE_BASED_RUN`): they count no owner and are never freed, as the
//! static empty headers are not.
//!
//! A run's front room: `front` values the run holds before its first value, which a front
//! removal leaves (the header stays put, so the run id never moves). `capacity` counts the
//! values after that room. A narrow run packs two `u32` values to a word.
//!
//! A young array's run (`ArrayElements::young`) is a run no owner counts (owners zero), so the
//! run is in this arena beside every other.

use super::side_arena::{ArenaId, ArenaReader, SideArena};
use crate::staged::element_run_layout::{
    ELEMENT_RUN_CAPACITY_OFFSET, ELEMENT_RUN_FRONT_OFFSET, ELEMENT_RUN_HEADER_BYTES,
    ELEMENT_RUN_LEN_OFFSET, ELEMENT_RUN_OTHERS_OFFSET, ELEMENT_RUN_OWNERS_OFFSET,
    ELEMENT_RUN_STRIDE, RunHeaderWords,
};
use crate::staged::encodings::{DOUBLE_LEN, ENCODED_LEN, LEN_FLAGS_MASK, NARROW_LEN, Origin};
use crate::staged::object_encoding::{BIASED, HEADER_CAPACITY_MASK, KEEP_WIDE};
use std::mem::{align_of, size_of};

/// A run's header, at its first word. Its fields are read and written by offset, so the consts
/// below name each field's place for generated code. `align(8)` rounds the five `u32` fields
/// to three words, so the header is whole words with no hidden padding in its fields.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunHeader {
    /// Owners of this run; zero where no owner counts it.
    pub(crate) owners: u32,
    /// The values the run holds, with the `NARROW_LEN`, `DOUBLE_LEN` and origin flags.
    pub(crate) len: u32,
    /// The values the run has room for after its front room, with the allocator's flags.
    pub(crate) capacity: u32,
    /// How many values below `len` are not int32s (`OTHERS_UNKNOWN` when uncounted).
    pub(crate) others: u32,
    /// The values of front room before the run's first value (a front removal's gain).
    pub(crate) front: u32,
}

/// Words a run's header takes, ahead of its elements.
pub(crate) const ELEMENT_RUN_HEADER_WORDS: usize = ELEMENT_RUN_HEADER_BYTES / size_of::<u64>();
// The header's layout is `staged::element_run_layout`, the single source the stencils share; these
// checks keep `RunHeader` equal to it.
const _: () = assert!(size_of::<RunHeader>() == ELEMENT_RUN_HEADER_BYTES);
const _: () = assert!(align_of::<RunHeader>() == align_of::<RunHeaderWords>());
const _: () = assert!(std::mem::offset_of!(RunHeader, owners) == ELEMENT_RUN_OWNERS_OFFSET);
const _: () = assert!(std::mem::offset_of!(RunHeader, len) == ELEMENT_RUN_LEN_OFFSET);
const _: () = assert!(std::mem::offset_of!(RunHeader, capacity) == ELEMENT_RUN_CAPACITY_OFFSET);
const _: () = assert!(std::mem::offset_of!(RunHeader, others) == ELEMENT_RUN_OTHERS_OFFSET);
const _: () = assert!(std::mem::offset_of!(RunHeader, front) == ELEMENT_RUN_FRONT_OFFSET);
const _: () = assert!(ELEMENT_RUN_STRIDE as usize == size_of::<u64>());

/// How a run stores its values: a `Value` word each, a narrow `u32` each (two to a word), or a
/// raw double word each (`DOUBLE_LEN`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    Wide,
    Narrow,
    Double,
}

impl Encoding {
    /// The words the elements of `capacity` values take.
    fn words(self, capacity: usize) -> usize {
        match self {
            Encoding::Narrow => capacity.div_ceil(2),
            Encoding::Wide | Encoding::Double => capacity,
        }
    }

    /// The bytes one value takes in this encoding.
    pub(crate) const fn width(self) -> usize {
        match self {
            Encoding::Narrow => size_of::<u32>(),
            Encoding::Wide | Encoding::Double => size_of::<u64>(),
        }
    }

    /// This encoding's bits in a header length word.
    const fn len_bits(self) -> u32 {
        match self {
            Encoding::Wide => 0,
            Encoding::Narrow => NARROW_LEN,
            Encoding::Double => DOUBLE_LEN,
        }
    }
}

/// What `ElementArena::alloc` makes a run of: its encoding and its origin (`Origin::One` for a
/// 1-based dense array).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ElementKind {
    pub(crate) encoding: Encoding,
    pub(crate) origin: Origin,
}

/// The id of a backing's run: its first word's index in the arena. `NO_PART` (zero) names none.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ElementRun(u32);

/// The shared empty backing of a 0-based array: no elements, no owner, never freed.
pub(crate) const EMPTY_RUN: ElementRun = ElementRun(1);
/// The shared empty backing of a 1-based array (`Origin::One` in its length word).
pub(crate) const EMPTY_ONE_BASED_RUN: ElementRun = ElementRun(1 + ELEMENT_RUN_HEADER_WORDS as u32);

impl ElementRun {
    /// The id a record word holds.
    pub(crate) const fn raw(self) -> u32 {
        self.0
    }

    /// The run a record word holds (`raw`).
    pub(crate) const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    fn id(self) -> ArenaId<u64> {
        ArenaId::from_raw(self.0).expect("an element run is never NO_PART")
    }
}

/// A copy of a run's header, as `ElementArena::header` reads it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HeaderView(RunHeader);

impl HeaderView {
    /// The owners of the run; zero for an empty or young run.
    pub(crate) fn owners(self) -> u32 {
        self.0.owners
    }

    /// The values the run holds, flags cleared.
    pub(crate) fn len(self) -> usize {
        (self.0.len & !LEN_FLAGS_MASK) as usize
    }

    /// The values the run has room for, allocator flags cleared.
    pub(crate) fn capacity(self) -> usize {
        (self.0.capacity & HEADER_CAPACITY_MASK) as usize
    }

    /// How many values below `len` are not int32s.
    pub(crate) fn others(self) -> u32 {
        self.0.others
    }

    /// The values of front room before the run's first value.
    pub(crate) fn front(self) -> usize {
        self.0.front as usize
    }

    /// The header's capacity word, its flags included (`BIASED`, `KEEP_WIDE`).
    pub(crate) fn capacity_word(self) -> u32 {
        self.0.capacity
    }

    /// Whether the run is 0-based or 1-based.
    pub(crate) fn origin(self) -> Origin {
        Origin::of_header(self.0.len)
    }

    /// How the run stores its values.
    pub(crate) fn encoding(self) -> Encoding {
        match self.0.len & ENCODED_LEN {
            0 => Encoding::Wide,
            NARROW_LEN => Encoding::Narrow,
            DOUBLE_LEN => Encoding::Double,
            _ => unreachable!("a run is narrow or double, never both"),
        }
    }

    /// The words the whole run takes, its header and front room included.
    pub(crate) fn run_words(self) -> usize {
        ELEMENT_RUN_HEADER_WORDS + self.encoding().words(self.front() + self.capacity())
    }
}

/// The element backings of a heap's arrays: one run each, in one side arena of `u64` words.
pub struct ElementArena {
    pub(super) words: SideArena<u64>,
}

// SAFETY: the parallel mark and sweep share the arena read-only. Its cells (the growing range,
// the top, the free lists) change only in `alloc` and `release`, which run on the collector's
// thread outside the parallel phases, so no thread writes a cell another reads.
unsafe impl Sync for ElementArena {}

impl ElementArena {
    /// A new arena holding the two empty runs, or `None` where the system refuses its range.
    pub(crate) fn new() -> Option<Self> {
        let words = SideArena::new()?;
        let empty = words.alloc(ELEMENT_RUN_HEADER_WORDS as u32)?;
        let one_based = words.alloc(ELEMENT_RUN_HEADER_WORDS as u32)?;
        debug_assert!(empty == EMPTY_RUN.id() && one_based == EMPTY_ONE_BASED_RUN.id());
        let mut arena = Self { words };
        let zero = RunHeader { owners: 0, len: 0, capacity: 0, others: 0, front: 0 };
        *arena.header_mut(EMPTY_RUN) = zero;
        let one = Origin::One.header_bits();
        *arena.header_mut(EMPTY_ONE_BASED_RUN) = RunHeader { len: one, ..zero };
        Some(arena)
    }

    /// A run of `capacity` values of `kind`, with one owner and its values uninitialized
    /// (`ArrayElements::allocate`). The arena's range is full only past its address space.
    pub(crate) fn alloc(&mut self, kind: ElementKind, capacity: u32) -> ElementRun {
        assert!(capacity & !HEADER_CAPACITY_MASK == 0, "array backing capacity overflow");
        let words = ELEMENT_RUN_HEADER_WORDS + kind.encoding.words(capacity as usize);
        let words = u32::try_from(words).expect("array backing overflow");
        let id = self.words.alloc(words).expect("element arena is full");
        let run = ElementRun(id.raw());
        let len = kind.encoding.len_bits() | kind.origin.header_bits();
        *self.header_mut(run) = RunHeader { owners: 1, len, capacity, others: 0, front: 0 };
        run
    }

    /// The bytes a run of `kind` with `capacity` values takes, with no front room.
    pub(crate) fn bytes_for(kind: ElementKind, capacity: usize) -> usize {
        (ELEMENT_RUN_HEADER_WORDS + kind.encoding.words(capacity)) * size_of::<u64>()
    }

    /// The run's header, writable: its owners and fields change only where the caller owns it.
    pub(crate) fn header_mut(&mut self, run: ElementRun) -> &mut RunHeader {
        let words = self.words.run_mut(run.id(), ELEMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: as in `header`; `&mut self` makes the borrow unique.
        unsafe { &mut *words.as_mut_ptr().cast::<RunHeader>() }
    }

    /// `elements`, writable: the element words of the run, for its whole capacity.
    pub(crate) fn elements_mut(&mut self, run: ElementRun) -> &mut [u64] {
        let total = self.header(run).run_words();
        &mut self.words.run_mut(run.id(), total as u32)[ELEMENT_RUN_HEADER_WORDS..]
    }

    /// `value_bytes`, writable.
    pub(crate) fn value_bytes_mut(&mut self, run: ElementRun) -> &mut [u8] {
        let view = self.header(run);
        let front = view.front() * view.encoding().width();
        let words = self.elements_mut(run);
        let (ptr, len) = (words.as_mut_ptr().cast::<u8>(), words.len() * size_of::<u64>());
        // SAFETY: as in `value_bytes`, and `&mut self` makes the borrow unique.
        let bytes = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
        &mut bytes[front..]
    }

    /// Sets the count of values the run holds, keeping its flags (`UniqueElements::set_len`).
    pub(crate) fn set_len(&mut self, run: ElementRun, len: u32) {
        let capacity = self.header(run).capacity();
        debug_assert!(len as usize <= capacity, "a run holds more values than its capacity");
        let header = self.header_mut(run);
        header.len = len | (header.len & LEN_FLAGS_MASK);
    }

    /// A run of `capacity` values of `kind` that no owner counts yet, for a young array's values
    /// (`ArrayElements::young`): an owner count of zero, which its one holder's release frees.
    pub(crate) fn alloc_young(&mut self, kind: ElementKind, capacity: u32) -> ElementRun {
        let run = self.alloc(kind, capacity);
        self.header_mut(run).owners = 0;
        run
    }

    /// Adds an owner to the run. A young run counts no owner, so this changes nothing for it.
    pub(crate) fn retain(&mut self, run: ElementRun) {
        let header = self.header_mut(run);
        if header.owners != 0 {
            header.owners = header.owners.checked_add(1).expect("array backing owners overflow");
        }
    }

    /// Drops an owner of the run; the last one frees it. A young run counts no owner, and its one
    /// holder gives it up here, so it is freed too; the shared empty runs have no capacity and
    /// are never freed.
    pub(crate) fn release(&mut self, run: ElementRun) {
        let view = self.header(run);
        match view.owners() {
            0 if view.capacity() == 0 => {}
            0 | 1 => {
                let words = view.run_words() as u32;
                self.words.release(run.id(), words);
            }
            owners => self.header_mut(run).owners = owners - 1,
        }
    }

    /// A run with room for `new_capacity` values of `run`'s kind that holds its first values, and
    /// releases `run` (the old run's owner given up). Front room is not kept; `KEEP_WIDE` is.
    pub(crate) fn resize(&mut self, run: ElementRun, new_capacity: u32) -> ElementRun {
        let old = self.header(run);
        let kind = ElementKind { encoding: old.encoding(), origin: old.origin() };
        let (keep, others) = (old.len().min(new_capacity as usize), old.others());
        let flags = old.capacity_word() & KEEP_WIDE;
        let fresh = self.alloc(kind, new_capacity);
        self.copy_values(run, fresh, keep);
        let header = self.header_mut(fresh);
        header.others = others;
        header.capacity |= flags;
        self.set_len(fresh, keep as u32);
        self.release(run);
        fresh
    }

    /// A run of `kind` with `front` values of room before its first value and `capacity` after
    /// it, holding the first `len` values of `run`; `run` is released (`UniqueElements::prepend`'s
    /// regrowth of its front room). Its header keeps the old count of other values.
    pub(crate) fn regrow_front(&mut self, run: ElementRun, front: u32) -> ElementRun {
        let old = self.header(run);
        let kind = ElementKind { encoding: old.encoding(), origin: old.origin() };
        let (len, capacity, others) = (old.len(), old.capacity(), old.others());
        let fresh = self.alloc(kind, front + capacity as u32);
        let header = self.header_mut(fresh);
        header.front = front;
        header.capacity = capacity as u32 | BIASED;
        header.others = others;
        self.copy_values(run, fresh, len);
        self.set_len(fresh, len as u32);
        self.release(run);
        fresh
    }

    /// Copies the first `keep` values of `from`, from its first value past its front room, to
    /// the first value of `to`. Both runs share the encoding, so a value is the same width in each.
    pub(crate) fn copy_values(&mut self, from: ElementRun, to: ElementRun, keep: usize) {
        let width = self.header(from).encoding().width();
        let source = self.value_bytes(from).as_ptr();
        let target = self.value_bytes_mut(to).as_mut_ptr();
        // SAFETY: `from` holds `keep` values from its first value, and `to` has room for them
        // (its capacity is at least `keep`). The runs are distinct, so the ranges do not overlap.
        unsafe { std::ptr::copy_nonoverlapping(source, target, keep * width) };
    }
}

impl ElementArena {
    /// The runs' base address, fixed for the arena's life: the base staged code adds `run * stride` to.
    pub(crate) fn runs_base(&self) -> *const u64 {
        self.words.base_ptr()
    }
}

impl crate::heap::Heap {
    /// The element arena's run base (`staged::Table::ElementRuns`).
    pub fn element_run_base(&self) -> *const u64 {
        self.element_arena.runs_base()
    }

    /// The environment arena's run base (`staged::Table::EnvironmentRuns`).
    pub fn environment_run_base(&self) -> *const u64 {
        self.environment_runs.base()
    }

    /// The header address of the environment run `run` (`EnvironmentRuns::header_address`).
    pub fn environment_header_address(&self, run: crate::heap::EnvironmentRun) -> *const usize {
        self.environment_runs.header_address(run)
    }
}

/// The read primitive of an element arena: the words of a run from its first word. The arena and
/// a round's reader both read runs through it, so every header, element and value read is written
/// once, here.
pub(crate) trait ElementRead {
    /// The first `count` words of the run `run` names.
    fn run_words_at(&self, run: ElementRun, count: u32) -> &[u64];

    /// A copy of the run's header.
    fn header(&self, run: ElementRun) -> HeaderView {
        let words = self.run_words_at(run, ELEMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: a run's first two words hold a `RunHeader` (four `u32`s, every bit pattern
        // valid), and the arena's words are `u64`-aligned, so the read is aligned.
        HeaderView(unsafe { words.as_ptr().cast::<RunHeader>().read() })
    }

    /// The element words of the run, one per value (two per word when narrow), for its whole
    /// capacity.
    fn elements(&self, run: ElementRun) -> &[u64] {
        let total = self.header(run).run_words();
        &self.run_words_at(run, total as u32)[ELEMENT_RUN_HEADER_WORDS..]
    }

    /// The bytes the run's allocation takes, its header and front room included; zero for an
    /// empty run with no room (the shared empty headers own none).
    fn run_bytes(&self, run: ElementRun) -> usize {
        let view = self.header(run);
        match view.capacity() + view.front() {
            0 => 0,
            _ => view.run_words() * size_of::<u64>(),
        }
    }

    /// The run's values from its first value, past front room, as bytes: `len` values of its
    /// encoding start there, and the bytes run to the end of its allocation.
    fn value_bytes(&self, run: ElementRun) -> &[u8] {
        let view = self.header(run);
        let words = self.elements(run);
        let front = view.front() * view.encoding().width();
        // SAFETY: the element words are initialized `u64`s, viewed here as their bytes.
        let bytes = unsafe {
            std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), words.len() * size_of::<u64>())
        };
        &bytes[front..]
    }
}

impl ElementRead for ElementArena {
    fn run_words_at(&self, run: ElementRun, count: u32) -> &[u64] {
        self.words.run(run.id(), count)
    }
}

/// A read-only snapshot of an element arena for one stop-the-world round (`ElementRead`).
#[derive(Clone, Copy)]
pub(crate) struct ElementReader {
    words: ArenaReader<u64>,
}

impl ElementRead for ElementReader {
    fn run_words_at(&self, run: ElementRun, count: u32) -> &[u64] {
        self.words.run(run.id(), count)
    }
}

impl ElementArena {
    /// A read-only snapshot of the arena for a round's workers (`ElementReader`).
    pub(crate) fn reader(&self) -> ElementReader {
        ElementReader { words: self.words.reader() }
    }
}

impl Default for ElementArena {
    fn default() -> Self {
        Self::new().expect("the system refused the element arena's address range")
    }
}
