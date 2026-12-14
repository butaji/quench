//! Environment slots in a side arena: one run per environment record, its header words then its
//! slots. A record names its run by an `EnvironmentRun` (the run's first word's index in the arena),
//! not by an address, so a record holds it as a `u32` and a startup image keeps the runs verbatim.
//!
//! The header is `EnvironmentRunHeader`: the run's slot words (`len`), its sparse flag, the collection
//! link it was made in (`epoch`, the parent record id and the parent's run). The slots follow it, one
//! `Value` word each. A sparse run's body is its owner and listed pairs (`slots.rs`), as before.
//!
//! Native code reads a run through the arena's base (`staged::Table::EnvironmentRuns`) and the run's
//! id, the same way element runs are read (`native.rs`). A storage laid out in place (a window's
//! slots in its frame, `staged::call_environment`) has no run; it names its header's address.

use super::side_arena::{ArenaId, ArenaReader, SideArena};

mod copies;
mod native;
mod slots;
pub(crate) use copies::SlotCopy;
pub(crate) use slots::EnvironmentRead;
#[cfg(test)]
pub(crate) use slots::SPARSE_CLONE_MIN_SLOTS;
use crate::staged::environment_run_layout::{
    ENVIRONMENT_RUN_EPOCH_OFFSET, ENVIRONMENT_RUN_FLAGS_OFFSET, ENVIRONMENT_RUN_HEADER_BYTES,
    ENVIRONMENT_RUN_LEN_OFFSET, ENVIRONMENT_RUN_PARENT_OFFSET, ENVIRONMENT_RUN_PARENT_RUN_OFFSET,
    ENVIRONMENT_RUN_TAG,
};
use std::mem::{align_of, offset_of, size_of};

/// A run's header, at its first word. The fields are read by offset from the staged code too, so
/// the consts below check this struct against `staged::environment_run_layout`.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnvironmentRunHeader {
    /// The slot words the body holds (a sparse run's listing included).
    pub(crate) len: u32,
    /// `ENVIRONMENT_RUN_SPARSE` on a sparse run.
    pub(crate) flags: u32,
    /// The collection epoch the link was made in, plus one; zero for no link.
    pub(crate) epoch: u64,
    /// The parent environment's record id, as the link recorded it.
    pub(crate) parent: u32,
    /// The parent environment's run, which a capture walk of the same collection hops to.
    pub(crate) parent_run: u32,
}

/// Words a run's header takes, ahead of its slots.
pub(crate) const ENVIRONMENT_RUN_HEADER_WORDS: usize = ENVIRONMENT_RUN_HEADER_BYTES / size_of::<u64>();
const _: () = assert!(size_of::<EnvironmentRunHeader>() == ENVIRONMENT_RUN_HEADER_BYTES);
const _: () = assert!(align_of::<EnvironmentRunHeader>() == size_of::<u64>());
const _: () = assert!(offset_of!(EnvironmentRunHeader, len) == ENVIRONMENT_RUN_LEN_OFFSET);
const _: () = assert!(offset_of!(EnvironmentRunHeader, flags) == ENVIRONMENT_RUN_FLAGS_OFFSET);
const _: () = assert!(offset_of!(EnvironmentRunHeader, epoch) == ENVIRONMENT_RUN_EPOCH_OFFSET);
const _: () = assert!(offset_of!(EnvironmentRunHeader, parent) == ENVIRONMENT_RUN_PARENT_OFFSET);
const _: () = assert!(
    offset_of!(EnvironmentRunHeader, parent_run) == ENVIRONMENT_RUN_PARENT_RUN_OFFSET
);

/// The words a window's storage laid out in place takes: the run header's words and no more. The
/// window's entry names the header's address (word-aligned, so untagged), so the header reads as a
/// run's does (`staged::call_environment`).
pub const IN_PLACE_SLOTS_WORDS: usize = ENVIRONMENT_RUN_HEADER_WORDS;

/// The id of an environment's run: its first word's index in the arena. Zero names none.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvironmentRun(u32);

impl EnvironmentRun {
    /// The id a record word holds.
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// The run a record word holds (`raw`).
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The storage word that names this run to native code: its id, tagged (`ENVIRONMENT_RUN_TAG`).
    pub(crate) const fn storage_word(self) -> u64 {
        (self.0 as u64) << 1 | ENVIRONMENT_RUN_TAG
    }

    pub(super) fn id(self) -> ArenaId<u64> {
        ArenaId::from_raw(self.0).expect("an environment run is never NO_PART")
    }
}

/// The environment runs of a heap: one run per environment record, in one side arena of `u64` words.
pub struct EnvironmentRuns {
    pub(super) words: SideArena<u64>,
}

impl EnvironmentRuns {
    /// A new arena, or `None` where the system refuses its range.
    pub(crate) fn new() -> Option<Self> {
        Some(Self { words: SideArena::new()? })
    }

    /// The runs' base address, fixed for the arena's life: the base native code adds `run * stride` to.
    pub fn base(&self) -> *const u64 {
        self.words.base_ptr()
    }

    /// A run of `len` slot words, its header set with no sparse listing and no link. The slots are
    /// the caller's to write (`body_mut`).
    pub(crate) fn alloc(&mut self, len: u32) -> EnvironmentRun {
        let words = ENVIRONMENT_RUN_HEADER_WORDS as u32 + len;
        let id = self.words.alloc(words).expect("environment arena is full");
        let run = EnvironmentRun(id.raw());
        *self.header_mut(run) =
            EnvironmentRunHeader { len, flags: 0, epoch: 0, parent: 0, parent_run: 0 };
        run
    }

    /// The bytes a run's allocation takes, its header included.
    pub(crate) fn allocated_bytes(&self, run: EnvironmentRun) -> usize {
        (ENVIRONMENT_RUN_HEADER_WORDS + self.header(run).len as usize) * size_of::<u64>()
    }

    /// Drops a run's collection link: a restored run's link names a collection of the saved heap.
    pub(crate) fn unlink(&mut self, run: EnvironmentRun) {
        self.header_mut(run).epoch = 0;
    }

    /// Frees a run, which its record gave up at its sweep (or at its release).
    pub(crate) fn release(&self, run: EnvironmentRun) {
        let words = ENVIRONMENT_RUN_HEADER_WORDS as u32 + self.header(run).len;
        self.words.release(run.id(), words);
    }

    /// A copy of the run's header.
    pub(crate) fn header(&self, run: EnvironmentRun) -> EnvironmentRunHeader {
        let words = self.words.run(run.id(), ENVIRONMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: a run's first words hold an `EnvironmentRunHeader` (every field's bit pattern is
        // valid), and the arena's words are `u64`-aligned, so the read is aligned.
        unsafe { words.as_ptr().cast::<EnvironmentRunHeader>().read() }
    }

    /// The run's header, writable.
    pub(crate) fn header_mut(&mut self, run: EnvironmentRun) -> &mut EnvironmentRunHeader {
        let words = self.words.run_mut(run.id(), ENVIRONMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: as `header`; `&mut self` makes the borrow unique.
        unsafe { &mut *words.as_mut_ptr().cast::<EnvironmentRunHeader>() }
    }

    /// The run's slot words, its sparse listing included.
    pub(crate) fn body(&self, run: EnvironmentRun) -> &[u64] {
        let total = ENVIRONMENT_RUN_HEADER_WORDS as u32 + self.header(run).len;
        &self.words.run(run.id(), total)[ENVIRONMENT_RUN_HEADER_WORDS..]
    }

    /// The run's slot words, writable.
    pub(crate) fn body_mut(&mut self, run: EnvironmentRun) -> &mut [u64] {
        let total = ENVIRONMENT_RUN_HEADER_WORDS as u32 + self.header(run).len;
        &mut self.words.run_mut(run.id(), total)[ENVIRONMENT_RUN_HEADER_WORDS..]
    }

    /// A read-only snapshot of the arena for one stop-the-world round's workers.
    pub(crate) fn reader(&self) -> EnvironmentReader {
        EnvironmentReader { words: self.words.reader() }
    }

}

impl EnvironmentRead for EnvironmentRuns {
    fn run_header(&self, run: EnvironmentRun) -> EnvironmentRunHeader {
        self.header(run)
    }

    fn run_body(&self, run: EnvironmentRun) -> &[u64] {
        self.body(run)
    }
}

/// A read-only snapshot of the environment runs for one round (`EnvironmentRuns::reader`).
#[derive(Clone, Copy)]
pub(crate) struct EnvironmentReader {
    words: ArenaReader<u64>,
}

impl EnvironmentRead for EnvironmentReader {
    fn run_header(&self, run: EnvironmentRun) -> EnvironmentRunHeader {
        let words = self.words.run(run.id(), ENVIRONMENT_RUN_HEADER_WORDS as u32);
        // SAFETY: as `EnvironmentRuns::header`.
        unsafe { words.as_ptr().cast::<EnvironmentRunHeader>().read() }
    }

    fn run_body(&self, run: EnvironmentRun) -> &[u64] {
        let total = ENVIRONMENT_RUN_HEADER_WORDS as u32 + self.run_header(run).len;
        &self.words.run(run.id(), total)[ENVIRONMENT_RUN_HEADER_WORDS..]
    }
}

impl Default for EnvironmentRuns {
    fn default() -> Self {
        Self::new().expect("the system refused the environment arena's address range")
    }
}
