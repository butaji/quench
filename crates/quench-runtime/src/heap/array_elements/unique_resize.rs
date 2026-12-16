//! Growth and shrinkage of a unique backing: pushes, removals, splices and resizes.

use super::*;

impl UniqueElements {
    #[inline]
    pub(super) fn set_len(&mut self, arena: &mut ElementArena, len: usize) {
        debug_assert!(len <= self.0.capacity(arena));
        if self.0.capacity(arena) != 0 {
            let header = arena.header_mut(self.0.run);
            header.len = len as u32 | (header.len & LEN_FLAGS_MASK);
        }
    }

    /// Room for `additional` more values, growing by half (`GrowthPolicy::Half`). Inline: a run
    /// with room, the common append, tests its capacity alone.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn reserve(&mut self, arena: &mut ElementArena, additional: usize) {
        let required = self
            .0
            .len(arena)
            .checked_add(additional)
            .expect("array backing overflow");
        if required > self.0.capacity(arena) {
            self.grow_for(arena, required);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn grow_for(&mut self, arena: &mut ElementArena, required: usize) {
        if self.0.front(arena) != 0 {
            self.unbias(arena);
            if required <= self.0.capacity(arena)
                && self.0.len(arena) <= self.0.capacity(arena) / COMPACT_LIVE_DIVISOR
            {
                return;
            }
        }
        let grown = grown_capacity(
            self.0.capacity(arena),
            required,
            GrowthPolicy::Half {
                minimum: MIN_GROWN_CAPACITY,
            },
        );
        self.grow_to(arena, grown);
    }

    /// Moves this unique run to a run of `capacity` values, its values kept (`ElementArena::resize`).
    pub(super) fn grow_to(&mut self, arena: &mut ElementArena, capacity: usize) {
        u32::try_from(capacity)
            .ok()
            .filter(|word| word & (BIASED | KEEP_WIDE) == 0)
            .expect("array backing capacity overflow");
        self.0.run = arena.resize(self.0.run, capacity as u32);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn push(&mut self, arena: &mut ElementArena, value: Value) {
        let len = self.0.len(arena);
        self.reserve(arena, 1);
        self.recount(arena, other(value), 0);
        // SAFETY: `reserve` made room for one more value.
        unsafe { self.0.wide_ptr_mut(arena).add(len).write(value) };
        self.set_len(arena, len + 1);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn pop(&mut self, arena: &mut ElementArena) -> Option<Value> {
        let len = self.0.len(arena).checked_sub(1)?;
        let value = self.0.read(arena, len);
        self.recount(arena, 0, other(value));
        self.set_len(arena, len);
        Some(value)
    }

    #[inline]
    pub(crate) fn truncate(&mut self, arena: &mut ElementArena, len: usize) {
        if len < self.0.len(arena) {
            let removed = others(&self.values(arena)[len..]);
            self.recount(arena, 0, removed);
            self.set_len(arena, len);
        }
    }

    pub(crate) fn resize(&mut self, arena: &mut ElementArena, len: usize, value: Value) {
        let current = self.0.len(arena);
        if len <= current {
            self.truncate(arena, len);
            return;
        }
        self.reserve(arena, len - current);
        self.recount(arena, other(value) * (len - current) as u32, 0);
        let target = self.0.wide_ptr_mut(arena);
        // SAFETY: `reserve` made room for the values up to `len`.
        unsafe {
            for slot in current..len {
                target.add(slot).write(value);
            }
        }
        self.set_len(arena, len);
    }

    /// Appends `values`, which are not in this run.
    pub(crate) fn extend_from_slice(&mut self, arena: &mut ElementArena, values: &[Value]) {
        let len = self.0.len(arena);
        self.reserve(arena, values.len());
        self.recount(arena, others(values), 0);
        // SAFETY: `reserve` made room; `values` cannot alias this unique run's spare room.
        unsafe {
            std::ptr::copy_nonoverlapping(
                values.as_ptr(),
                self.0.wide_ptr_mut(arena).add(len),
                values.len(),
            )
        };
        self.set_len(arena, len + values.len());
    }

    pub(crate) fn remove(&mut self, arena: &mut ElementArena, index: usize) -> Value {
        let len = self.0.len(arena);
        assert!(index < len, "array removal index out of bounds");
        let value = self.0.read(arena, index);
        self.recount(arena, 0, other(value));
        if index == 0 && len >= TRIM_MIN_LEN && self.0.capacity(arena) != 0 {
            self.trim_front(arena);
            return value;
        }
        // SAFETY: the tail shifts down within the initialized values.
        unsafe {
            let at = self.0.wide_ptr_mut(arena).add(index);
            std::ptr::copy(at.add(1), at, len - index - 1);
        }
        self.set_len(arena, len - 1);
        value
    }

    /// Replaces the values in `range` with `values`, as `Vec::splice` does. `values` is not in
    /// this run.
    pub(crate) fn splice(&mut self, arena: &mut ElementArena, range: std::ops::Range<usize>, values: &[Value]) {
        let len = self.0.len(arena);
        assert!(range.start <= range.end && range.end <= len, "array splice out of bounds");
        if range.end == 0 && len >= TRIM_MIN_LEN {
            return self.prepend(arena, values);
        }
        let removed = range.end - range.start;
        if values.len() > removed {
            self.reserve(arena, values.len() - removed);
        }
        let new_len = len - removed + values.len();
        let gone = others(&self.values(arena)[range.clone()]);
        self.recount(arena, others(values), gone);
        // SAFETY: the tail moves within the reserved run, then `values` fills the gap.
        unsafe {
            let base = self.0.wide_ptr_mut(arena);
            std::ptr::copy(base.add(range.end), base.add(range.start + values.len()), len - range.end);
            std::ptr::copy_nonoverlapping(values.as_ptr(), base.add(range.start), values.len());
        }
        self.set_len(arena, new_len);
    }

    #[inline]
    pub fn capacity(&self, arena: &impl RunRead<HeaderView>) -> usize {
        self.0.capacity(arena)
    }
}
