//! The object arena: tuples, cells and closures as blocks of one `Vec<Boxed>`. A block is a header
//! word then its payload; a word names a block by its offset, so a field read is one load of the
//! header (its length in the top bits, a plain shift) and one checked index into the payload.
//!
//! Memory-safety invariant (what `payload` relies on): the blocks tile `words` exactly, in one chain
//! from offset 0. A block's header sits at its offset, its size covers the header and its `len`
//! payload words (`1 + len <= size`), and `off + size <= words.len()`. Blocks never move, and a
//! block's size never changes: the collector frees a block in place (its header keeps the size,
//! with length 0) and `alloc` reuses it only for a block of the same size (`bins`). So an offset
//! that was ever a block start still is one, and its payload lies within `words`, whatever a word
//! names. Only an offset that is not a block start is unsafe to read, and the heap never makes one:
//! a tuple, cell or closure word is made by `alloc` for a block, and an integer used as a cell
//! address goes through `block`, which checks the header's kind and length.
//!
//! Liveness (the collector's part): every word the program still reads must be a root given to
//! `collect` or reachable from one, so its block is not freed while it is live. A word that is
//! not (its block freed, not yet reused) reads an empty payload, so its index faults as out of
//! bounds rather than reading anything; a block freed and reused for another object of the same
//! size would be read as that object, which only a missed root could cause.

use crate::repr::word::Boxed;

/// What a block holds. `Free` blocks are on a bin and hold nothing reachable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Free = 0,
    Tuple = 1,
    Cell = 2,
    Closure = 3,
}

/// Header layout: the block size in words (header included) in the low bits, the kind above it,
/// the mark bit, and the payload length in the top bits.
const SIZE_BITS: u32 = 30;
const SIZE_MASK: u64 = (1 << SIZE_BITS) - 1;
const KIND_SHIFT: u32 = SIZE_BITS;
const KIND_MASK: u64 = 0b11;
const MARK_BIT: u64 = 1 << (KIND_SHIFT + 2);
const LEN_SHIFT: u32 = KIND_SHIFT + 3;
const LEN_MASK: u64 = (1 << (u64::BITS - LEN_SHIFT)) - 1;

/// Blocks up to this many words are sized exactly; larger ones round up to a power of two.
const EXACT_SIZE: usize = 64;
const EXACT_LOG2: u32 = 6;
/// One bin per exact size, then one per power of two above `EXACT_SIZE`.
const BINS: usize = EXACT_SIZE + 1 + SIZE_BITS as usize;

/// The payload words a closure holds before its captured values: its function and its arity.
pub(super) const CLOSURE_FIXED: usize = 2;

/// The header word's fields (`header` and the accessors below read and write them).
fn header(kind: Kind, size: usize, len: usize) -> u64 {
    (kind as u64) << KIND_SHIFT | size as u64 | (len as u64) << LEN_SHIFT
}

#[inline]
fn size_of(h: u64) -> usize {
    (h & SIZE_MASK) as usize
}

#[inline]
fn kind_of(h: u64) -> Kind {
    match (h >> KIND_SHIFT) & KIND_MASK {
        0 => Kind::Free,
        1 => Kind::Tuple,
        2 => Kind::Cell,
        _ => Kind::Closure,
    }
}

#[inline(always)]
fn has_kind(h: u64, kind: Kind) -> bool {
    (h >> KIND_SHIFT) & KIND_MASK == kind as u64
}

#[inline(always)]
fn len_of(h: u64) -> usize {
    ((h >> LEN_SHIFT) & LEN_MASK) as usize
}

/// The block size for a payload of `len` words: exact up to `EXACT_SIZE`, then a power of two.
fn block_size(len: usize) -> usize {
    let size = len + 1;
    if size <= EXACT_SIZE { size } else { size.next_power_of_two() }
}

/// The bin of a block size: its exact size, or after `EXACT_SIZE` the log of its power of two.
fn bin_of(size: usize) -> usize {
    if size <= EXACT_SIZE { size } else { EXACT_SIZE + size.trailing_zeros() as usize - EXACT_LOG2 as usize }
}

#[derive(Default)]
pub(super) struct Arena {
    words: Vec<Boxed>,
    /// Freed block offsets by bin, reused by `alloc` for a block of the same size.
    bins: Vec<Vec<u32>>,
}

/// The number of live blocks of each kind: tuples, cells, closures.
pub(super) type Census = [usize; 3];

impl Arena {
    pub fn new() -> Self {
        Self { words: Vec::new(), bins: vec![Vec::new(); BINS] }
    }

    /// A new block of `kind` with `len` payload words, all nil. Returns its offset.
    #[inline]
    pub fn alloc(&mut self, kind: Kind, len: usize) -> u32 {
        self.alloc_with(kind, len, |payload| payload.fill(Boxed::NIL))
    }

    /// A new block of `kind` whose payload is `items`. Returns its offset.
    #[inline]
    pub fn alloc_from(&mut self, kind: Kind, items: &[Boxed]) -> u32 {
        self.alloc_with(kind, items.len(), |payload| payload.copy_from_slice(items))
    }

    /// A new block of `kind` with `len` payload words, written once by `init`. Returns its offset.
    #[inline]
    pub fn alloc_with(&mut self, kind: Kind, len: usize, init: impl FnOnce(&mut [Boxed])) -> u32 {
        let size = block_size(len);
        let off = match self.bins[bin_of(size)].pop() {
            Some(off) => off,
            None => {
                let off = u32::try_from(self.words.len()).expect("heap index overflow");
                self.words.resize(self.words.len() + size, Boxed::NIL);
                off
            }
        };
        let start = off as usize;
        self.words[start] = Boxed::from_bits(header(kind, size, len));
        init(&mut self.words[start + 1..start + 1 + len]);
        off
    }

    /// The arena's words, from offset 0: the blocks as they tile it (what `graft` copies).
    pub fn words(&self) -> &[Boxed] {
        &self.words
    }

    /// Appends a tiling of tuple blocks, copied from `blocks` with each payload word mapped by `map`
    /// (given the offset the first block lands at, `base`, which must be the arena's end). The
    /// copy is checked as it goes, and a failure leaves the arena as it was.
    pub fn graft(&mut self, blocks: &[Boxed], base: u32, map: impl Fn(Boxed) -> Option<Boxed>) -> Option<usize> {
        if base as usize != self.words.len() {
            return None;
        }
        let mut count = 0;
        let mut at = 0;
        while at < blocks.len() {
            let h = blocks[at].to_bits();
            let (size, len) = (size_of(h), len_of(h));
            let fits = size > 0 && at + size <= blocks.len() && 1 + len <= size;
            if !fits || !has_kind(h, Kind::Tuple) || !self.graft_block(&blocks[at..at + size], len, &map) {
                self.words.truncate(base as usize);
                return None;
            }
            count += 1;
            at += size;
        }
        Some(count)
    }

    /// Appends one block (`block` is its header and its `size - 1` payload words).
    fn graft_block(&mut self, block: &[Boxed], len: usize, map: &impl Fn(Boxed) -> Option<Boxed>) -> bool {
        self.words.push(Boxed::from_bits(block[0].to_bits() & !MARK_BIT));
        for &w in &block[1..=len] {
            match map(w) {
                Some(m) => self.words.push(m),
                None => return false,
            }
        }
        self.words.extend_from_slice(&block[1 + len..]);
        true
    }

    /// The payload of the block at `off`, which must be a block start (a word the heap made, see
    /// the module doc). One load of the header and no other check: the header's length is the
    /// payload's length, and the invariant puts the payload within `words`.
    #[inline(always)]
    pub fn payload(&self, off: u32) -> &[Boxed] {
        let start = off as usize;
        debug_assert!(start < self.words.len(), "a block start is an offset of the arena");
        // SAFETY: `off` is a block start (module doc), so `start < words.len()` and `words[start]`
        // is its header; `start + 1 + len <= start + size <= words.len()`, so the payload is in bounds.
        unsafe {
            let len = len_of(self.words.get_unchecked(start).to_bits());
            std::slice::from_raw_parts(self.words.as_ptr().add(start + 1), len)
        }
    }

    /// The payload of the block at `off` when it is of `kind` (`None` for any other word).
    #[inline(always)]
    pub fn block(&self, off: u32, kind: Kind) -> Option<&[Boxed]> {
        let start = off as usize;
        let h = self.words.get(start)?.to_bits();
        if !has_kind(h, kind) {
            return None;
        }
        self.words.get(start + 1..start + 1 + len_of(h))
    }

    #[inline(always)]
    pub fn block_mut(&mut self, off: u32, kind: Kind) -> Option<&mut [Boxed]> {
        let start = off as usize;
        let h = self.words.get(start)?.to_bits();
        has_kind(h, kind).then(|| &mut self.words[start + 1..start + 1 + len_of(h)])
    }

    /// Marks the block at `off`; true when it was not marked yet (the caller then scans it).
    pub fn mark(&mut self, off: u32) -> bool {
        let w = &mut self.words[off as usize];
        let h = w.to_bits();
        if kind_of(h) == Kind::Free || h & MARK_BIT != 0 {
            return false;
        }
        *w = Boxed::from_bits(h | MARK_BIT);
        true
    }

    /// Whether the block at `off` is marked in the current collection.
    pub fn is_marked(&self, off: u32) -> bool {
        self.words[off as usize].to_bits() & MARK_BIT != 0
    }

    /// The kind of the block at `off`, after `mark` (the caller reads its payload).
    #[inline(always)]
    pub fn kind(&self, off: u32) -> Kind {
        kind_of(self.words[off as usize].to_bits())
    }

    /// Frees every unmarked live block onto its bin and clears the marks. Free blocks stay where
    /// they are; the bins already hold them.
    pub fn sweep(&mut self) -> Census {
        let mut census = [0; 3];
        let mut off = 0;
        while off < self.words.len() {
            let h = self.words[off].to_bits();
            let size = size_of(h);
            match kind_of(h) {
                Kind::Free => {}
                kind if h & MARK_BIT != 0 => {
                    self.words[off] = Boxed::from_bits(h & !MARK_BIT);
                    census[kind as usize - 1] += 1;
                }
                _ => {
                    self.words[off] = Boxed::from_bits(header(Kind::Free, size, 0));
                    self.bins[bin_of(size)].push(u32::try_from(off).expect("heap index overflow"));
                }
            }
            off += size;
        }
        census
    }

    /// The live blocks of each kind (a walk of the arena: for tracing, not for the hot path).
    pub fn census(&self) -> Census {
        let mut census = [0; 3];
        let mut off = 0;
        while off < self.words.len() {
            let h = self.words[off].to_bits();
            if kind_of(h) != Kind::Free {
                census[kind_of(h) as usize - 1] += 1;
            }
            off += size_of(h);
        }
        census
    }
}
