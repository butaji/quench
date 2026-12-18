//! A backing's owners: allocation, young runs, retain and release, and copy-on-write.

use super::*;

impl ArrayElements {
    /// Whether this backing is a young run (`ArrayElements::young`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn is_young(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.owner_count(arena) == 0 && self.capacity(arena) != 0
    }

    /// Promotes a young backing kept by a collection: narrows it when narrowable, otherwise
    /// claims its unshared run in place (`owners = 1`).
    #[inline]
    pub(crate) fn survive_nursery(&mut self, arena: &mut ElementArena) {
        if !self.is_young(arena) {
            return;
        }
        let wide_bytes = self.allocated_bytes(arena);
        match self.narrowed(arena, wide_bytes) {
            Some(narrow) => self.replace_run(arena, narrow),
            None => {
                debug_assert_eq!(arena.header(self.run).owners(), 0);
                arena.header_mut(self.run).owners = 1;
            }
        }
    }

    /// The bytes the run's allocation takes (zero for the shared empty runs).
    #[inline]
    pub(crate) fn allocated_bytes(&self, arena: &impl RunRead<HeaderView>) -> usize {
        let view = arena.header(self.run);
        match view.capacity() + view.front() {
            0 => 0,
            _ => view.allocation_words() * std::mem::size_of::<u64>(),
        }
    }

    /// This array's values for writing: its own run, copied first when shared or young
    /// (or when it is the shared empty run, which only growth replaces).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn make_mut(&mut self, arena: &mut ElementArena) -> &mut UniqueElements {
        if !self.is_unique(arena) && self.capacity(arena) != 0 {
            self.detach(arena);
        }
        // SAFETY: `UniqueElements` is a transparent wrapper; the run is now this array's own,
        // or the empty run, which only growth replaces.
        unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn detach(&mut self, arena: &mut ElementArena) {
        if self.owner_count(arena) == 1 && self.leave_double_holes(arena) {
            return;
        }
        let fresh = self.widened(arena);
        self.replace_run(arena, fresh);
    }

    /// Takes `fresh` as this array's run and gives up the old one's owner.
    #[inline]
    pub(super) fn replace_run(&mut self, arena: &mut ElementArena, fresh: Self) {
        let old = std::mem::replace(self, fresh);
        old.release(arena);
    }

    /// A wide copy of this backing, of one owner. A copy of no values is the empty run of the
    /// same origin.
    pub(super) fn widened(&self, arena: &mut ElementArena) -> Self {
        let view = self.view(arena);
        if view.len() == 0 {
            return match view.origin() {
                Origin::One => Self::new_one_based(),
                Origin::Zero => Self::new(),
            };
        }
        if view.encoding() == Encoding::Wide {
            return self.wide_copy(arena);
        }
        self.encoded_copy(arena)
    }

    /// A copy of a wide backing's values, of one owner: a word copy, the count kept.
    fn wide_copy(&self, arena: &mut ElementArena) -> Self {
        let view = self.view(arena);
        let len = view.len();
        let copy = Self::allocate(arena, len, len);
        arena.copy_values(self.run, copy.run, len);
        let header = arena.header_mut(copy.run);
        header.others = view.others();
        header.len |= view.origin().header_bits();
        copy
    }

    /// A wide copy of an encoded backing's values, of one owner, marked `KEEP_WIDE`: a narrow
    /// one keeps its count of other values, a double one counts the values it copies.
    fn encoded_copy(&self, arena: &mut ElementArena) -> Self {
        let view = self.view(arena);
        let len = view.len();
        let mut copy = Self::allocate(arena, len, len);
        let target = copy.wide_ptr_mut(arena);
        // Read the source after allocation, which may have moved the arena.
        // SAFETY: the fresh run owns `len` slots disjoint from the source.
        let others = unsafe {
            if let Some(words) = self.narrow_words(arena) {
                construct::write_generated(target, words.len(), |i| Value::from_narrow(words[i]));
                view.others()
            } else {
                construct::write_generated(target, len, |i| self.read(arena, i))
            }
        };
        copy.set_others(arena, others);
        let header = arena.header_mut(copy.run);
        header.capacity |= KEEP_WIDE;
        header.len |= view.origin().header_bits();
        copy
    }

    /// Adds an owner to this backing and returns the new owner's handle. A young run has one
    /// owner, its array record: a copy owns a run of its own (`widened`). Only losing unique
    /// ownership can falsify a writable proof, so only that retires them.
    pub(crate) fn retain(&self, arena: &mut ElementArena) -> Self {
        let view = self.view(arena);
        match (view.owners(), view.capacity()) {
            (0, 0) => Self { run: self.run },
            (0, _) => self.widened(arena),
            _ => {
                if self.is_unique(arena) {
                    super::super::array_proofs::retire_array_storage_proofs();
                }
                arena.retain(self.run);
                Self { run: self.run }
            }
        }
    }

    /// Gives up this owner of the backing; the last one frees its run. A young run's one holder
    /// frees it, and the shared empty runs are never freed (`ElementArena::release`).
    #[inline]
    pub(crate) fn release(self, arena: &mut ElementArena) {
        arena.release(self.run);
    }
}
