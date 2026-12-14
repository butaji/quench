//! A backing's owners: allocation, young runs, retain and release, and copy-on-write.

use super::*;

impl ArrayElements {
    /// Whether this backing is a young run (`ArrayElements::young`).
    #[inline(always)]
    pub(crate) fn is_young(&self, arena: &impl ElementRead) -> bool {
        self.owner_count(arena) == 0 && self.capacity(arena) != 0
    }

    /// Detaches the young backing of an array a collection keeps: a narrow copy where it
    /// has one (`narrowed`), as unwritten young literals mostly stay unwritten.
    #[inline]
    pub(crate) fn survive_nursery(&mut self, arena: &mut ElementArena) {
        if !self.is_young(arena) {
            return;
        }
        let wide_bytes = self.allocated_bytes(arena);
        match self.narrowed(arena, wide_bytes) {
            Some(narrow) => self.replace_run(arena, narrow),
            None => self.detach(arena),
        }
    }

    /// The bytes the run's allocation takes (zero for the shared empty runs).
    #[inline]
    pub(crate) fn allocated_bytes(&self, arena: &impl ElementRead) -> usize {
        arena.run_bytes(self.run)
    }

    /// This array's values for writing: its own run, copied first when shared or young
    /// (or when it is the shared empty run, which only growth replaces).
    #[inline(always)]
    pub(crate) fn make_mut(&mut self, arena: &mut ElementArena) -> &mut UniqueElements {
        if !self.is_unique(arena) && self.capacity(arena) != 0 {
            self.detach(arena);
        }
        // SAFETY: `UniqueElements` is a transparent wrapper; the run is now this array's own,
        // or the empty run, which only growth replaces.
        unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }
    }

    /// `make_mut` of a run already this array's own and wide, which copies nothing; `None`,
    /// which changes nothing, where `make_mut` would copy it.
    #[inline(always)]
    pub(crate) fn unique_mut(&mut self, arena: &impl ElementRead) -> Option<&mut UniqueElements> {
        // SAFETY: `UniqueElements` is a transparent wrapper; the run is this array's own.
        self.is_unique(arena)
            .then(|| unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() })
    }

    #[cold]
    #[inline(never)]
    pub(super) fn detach(&mut self, arena: &mut ElementArena) {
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
        let mut counted = 0;
        for index in 0..len {
            let value = self.read(arena, index);
            counted += other(value);
            // SAFETY: the copy holds `len` slots from its first value.
            unsafe { target.add(index).write(value) };
        }
        let others = match view.encoding() {
            Encoding::Narrow => view.others(),
            _ => counted,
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
