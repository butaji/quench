//! Array element backings in a side arena: one run per backing, its header words then its elements.
//! A backing is named by an `ElementRun` (the run's first word in the arena), not by an address,
//! so a record can hold it as a `u32` and a startup image keeps it verbatim.
//!
//! The header is `RunHeader`: four `u32` fields in two words, the same fields as
//! `ArrayHeaderHead`. Its owner count lives in the run's own header words, so `retain` and
//! `release` change the count where the stencils will read it. The two empty backings are fixed
//! runs (`EMPTY_RUN`, `EMPTY_ONE_BASED_RUN`): they count no owner and are never freed, as the
//! static empty headers are not.
//!
//! Not yet: the `BIASED` front room (its bias word sits before the header in today's allocation,
//! which a run has no word for) and any caller. A narrow run packs two `u32` values to a word.

#![allow(dead_code)] // Step 1: no caller until the array backings move onto arena runs.

use super::side_arena::{ArenaId, SideArena};
use crate::staged::encodings::{DOUBLE_LEN, ENCODED_LEN, LEN_FLAGS_MASK, NARROW_LEN, Origin};
use crate::staged::object_encoding::HEADER_CAPACITY_MASK;

/// A run's header, at its first word. Its fields are read and written by offset, so the consts
/// below name each field's place for generated code.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunHeader {
    /// Owners of this run; zero where no owner counts it.
    owners: u32,
    /// The values the run holds, with the `NARROW_LEN`, `DOUBLE_LEN` and origin flags.
    len: u32,
    /// The values the run has room for, with the allocator's flags.
    capacity: u32,
    /// How many values below `len` are not int32s (`OTHERS_UNKNOWN` when uncounted).
    others: u32,
}

/// Words a run's header takes, ahead of its elements.
pub(crate) const ELEMENT_RUN_HEADER_WORDS: usize = std::mem::size_of::<RunHeader>() / 8;
const _: () = assert!(std::mem::size_of::<RunHeader>() % 8 == 0);

/// The word each header field sits in, counted from the run's first word.
pub(crate) const RUN_OWNERS_WORD: usize = std::mem::offset_of!(RunHeader, owners) / 8;
/// The word of the `len` field.
pub(crate) const RUN_LEN_WORD: usize = std::mem::offset_of!(RunHeader, len) / 8;
/// The word of the `capacity` field.
pub(crate) const RUN_CAPACITY_WORD: usize = std::mem::offset_of!(RunHeader, capacity) / 8;
/// The word of the `others` field.
pub(crate) const RUN_OTHERS_WORD: usize = std::mem::offset_of!(RunHeader, others) / 8;
/// The byte offset of the `owners` field within its run.
pub(crate) const RUN_OWNERS_BYTE: usize = std::mem::offset_of!(RunHeader, owners);
/// The byte offset of the `len` field within its run.
pub(crate) const RUN_LEN_BYTE: usize = std::mem::offset_of!(RunHeader, len);
/// The byte offset of the `capacity` field within its run.
pub(crate) const RUN_CAPACITY_BYTE: usize = std::mem::offset_of!(RunHeader, capacity);
/// The byte offset of the `others` field within its run.
pub(crate) const RUN_OTHERS_BYTE: usize = std::mem::offset_of!(RunHeader, others);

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

    /// The words the whole run takes, its header included.
    fn run_words(self) -> usize {
        ELEMENT_RUN_HEADER_WORDS + self.encoding().words(self.capacity())
    }
}

/// The element backings of a heap's arrays: one run each, in one side arena of `u64` words.
pub(crate) struct ElementArena {
    pub(super) words: SideArena<u64>,
}

impl ElementArena {
    /// A new arena holding the two empty runs, or `None` where the system refuses its range.
    pub(crate) fn new() -> Option<Self> {
        let mut words = SideArena::new()?;
        let empty = words.alloc(ELEMENT_RUN_HEADER_WORDS as u32)?;
        let one_based = words.alloc(ELEMENT_RUN_HEADER_WORDS as u32)?;
        debug_assert!(empty == EMPTY_RUN.id() && one_based == EMPTY_ONE_BASED_RUN.id());
        let mut arena = Self { words };
        let zero = RunHeader { owners: 0, len: 0, capacity: 0, others: 0 };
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
        *self.header_mut(run) = RunHeader { owners: 1, len, capacity, others: 0 };
        run
    }

    /// A copy of the run's header.
    pub(crate) fn header(&self, run: ElementRun) -> HeaderView {
        let words = self.words.run(run.id(), ELEMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: a run's first two words hold a `RunHeader` (four `u32`s, every bit pattern
        // valid), and the arena's words are `u64`-aligned, so the read is aligned.
        HeaderView(unsafe { words.as_ptr().cast::<RunHeader>().read() })
    }

    fn header_mut(&mut self, run: ElementRun) -> &mut RunHeader {
        let words = self.words.run_mut(run.id(), ELEMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: as in `header`; `&mut self` makes the borrow unique.
        unsafe { &mut *words.as_mut_ptr().cast::<RunHeader>() }
    }

    /// The element words of the run, one per value (two per word when narrow), for its whole
    /// capacity.
    pub(crate) fn elements(&self, run: ElementRun) -> &[u64] {
        let total = self.header(run).run_words();
        &self.words.run(run.id(), total as u32)[ELEMENT_RUN_HEADER_WORDS..]
    }

    /// `elements`, writable.
    pub(crate) fn elements_mut(&mut self, run: ElementRun) -> &mut [u64] {
        let total = self.header(run).run_words();
        &mut self.words.run_mut(run.id(), total as u32)[ELEMENT_RUN_HEADER_WORDS..]
    }

    /// Sets the count of values the run holds, keeping its flags (`UniqueElements::set_len`).
    pub(crate) fn set_len(&mut self, run: ElementRun, len: u32) {
        let capacity = self.header(run).capacity();
        debug_assert!(len as usize <= capacity, "a run holds more values than its capacity");
        let header = self.header_mut(run);
        header.len = len | (header.len & LEN_FLAGS_MASK);
    }

    /// Adds an owner to the run. An empty or young run counts no owner, so this changes nothing
    /// for it.
    pub(crate) fn retain(&mut self, run: ElementRun) {
        let header = self.header_mut(run);
        if header.owners != 0 {
            header.owners = header.owners.checked_add(1).expect("array backing owners overflow");
        }
    }

    /// Drops an owner of the run; the last one frees it (`ArrayElements::drop`). An empty or
    /// young run counts no owner, so it is never freed here.
    pub(crate) fn release(&mut self, run: ElementRun) {
        let view = self.header(run);
        match view.owners() {
            0 => {}
            1 => {
                let words = view.run_words() as u32;
                self.words.release(run.id(), words);
            }
            owners => self.header_mut(run).owners = owners - 1,
        }
    }

    /// A run with room for `new_capacity` values of `run`'s kind that holds its first values, and
    /// releases `run` (`ArrayElements::grow_to`, with the old run's owner given up).
    pub(crate) fn resize(&mut self, run: ElementRun, new_capacity: u32) -> ElementRun {
        let old = self.header(run);
        let kind = ElementKind { encoding: old.encoding(), origin: old.origin() };
        let keep = old.len().min(new_capacity as usize);
        let others = old.others();
        let fresh = self.alloc(kind, new_capacity);
        let words = kind.encoding.words(keep);
        let source = self.elements(run)[..words].as_ptr();
        let target = self.elements_mut(fresh)[..words].as_mut_ptr();
        // SAFETY: `fresh` is a new run and `run` is still held, so the two word ranges do not
        // overlap; `keep` values fit both capacities, so each range holds `words` words.
        unsafe { std::ptr::copy_nonoverlapping(source, target, words) };
        self.header_mut(fresh).others = others;
        self.set_len(fresh, keep as u32);
        self.release(run);
        fresh
    }
}

impl Default for ElementArena {
    fn default() -> Self {
        Self::new().expect("the system refused the element arena's address range")
    }
}
