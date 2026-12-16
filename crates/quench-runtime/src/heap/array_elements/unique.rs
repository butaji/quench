//! Writes to a unique backing: element stores, fills, copies and reversal.

use super::*;

impl UniqueElements {
    /// The unique run's values, as a slice of this array's arena run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn values<'a>(&'a self, arena: &'a impl RunRead<HeaderView>) -> &'a [Value] {
        // SAFETY: a unique run is wide; its first `len` values are initialized.
        unsafe { std::slice::from_raw_parts(self.0.wide_ptr(arena), self.0.len(arena)) }
    }

    /// The number of values the unique run holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn len(&self, arena: &ElementArena) -> usize {
        self.0.len(arena)
    }

    #[inline]
    pub(super) fn set_others(&mut self, arena: &mut ElementArena, others: u32) {
        self.0.set_others(arena, others);
    }

    /// Counts `added` other values in and `removed` out.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn recount(&mut self, arena: &mut ElementArena, added: u32, removed: u32) {
        if added != removed {
            let counted = self.0.others_count(arena);
            self.set_others(arena, recounted(counted, added, removed));
        }
    }

    /// Writes `value` at `index`, below the length.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn set(&mut self, arena: &mut ElementArena, index: usize, value: Value) {
        assert!(index < self.0.len(arena), "array store index out of bounds");
        let old = self.0.read(arena, index);
        self.recount(arena, other(value), other(old));
        // SAFETY: the index is below the length of this unique run.
        unsafe { self.0.wide_ptr_mut(arena).add(index).write(value) };
    }

    /// `value` at every index of `range`, counting the others it overwrites. The count of others
    /// the range holds is known without a scan when the run counts none, or when the range is
    /// the whole run and its count is known; then the range is a plain slice fill. Otherwise
    /// one pass counts the others it overwrites and stores `value` over them.
    pub(crate) fn fill(&mut self, arena: &mut ElementArena, range: std::ops::Range<usize>, value: Value) {
        let len = self.0.len(arena);
        assert!(range.start <= range.end && range.end <= len, "array fill out of bounds");
        let added = other(value) * range.len() as u32;
        let removed = self.overwrite(arena, range, len, value);
        self.recount(arena, added, removed);
    }

    /// Stores `value` over `range` of this run, `len` values long, and returns how many other
    /// values it overwrote: a known count, or one pass that counts them as it stores.
    fn overwrite(
        &mut self,
        arena: &mut ElementArena,
        range: std::ops::Range<usize>,
        len: usize,
        value: Value,
    ) -> u32 {
        let counted = self.0.others_count(arena);
        let known = if counted == 0 {
            Some(0)
        } else if counted != OTHERS_UNKNOWN && range.start == 0 && range.end == len {
            Some(counted)
        } else {
            None
        };
        // SAFETY: the range is within the length of this unique run, which owns its values.
        let slots = unsafe {
            std::slice::from_raw_parts_mut(self.0.wide_ptr_mut(arena).add(range.start), range.len())
        };
        match known {
            Some(removed) => {
                slots.fill(value);
                removed
            }
            None => {
                let mut removed = 0;
                for slot in slots {
                    removed += other(*slot);
                    *slot = value;
                }
                removed
            }
        }
    }

    /// Reverses the values and returns `true`, unless one is a hole (`Value::DELETED`): then nothing
    /// changes and this returns `false`. The count of other values is unchanged. A hole counts as
    /// other, so an exact count of zero proves there is none and the scan is skipped.
    #[inline]
    pub(crate) fn reverse_unless_holed(&mut self, arena: &mut ElementArena) -> bool {
        let len = self.0.len(arena);
        let holds_none = self.0.holds_no_hole(arena);
        // SAFETY: a unique run is wide; its first `len` values are initialized.
        let values = unsafe { std::slice::from_raw_parts_mut(self.0.wide_ptr_mut(arena), len) };
        if !holds_none && values.iter().any(|value| value.is_deleted()) {
            return false;
        }
        values.reverse();
        true
    }

    /// `values` at the indices from `start`. `values` is not in this run.
    pub(crate) fn copy_from(&mut self, arena: &mut ElementArena, start: usize, values: &[Value]) {
        let len = self.0.len(arena);
        assert!(start + values.len() <= len, "array copy out of bounds");
        let removed = others(&self.values(arena)[start..start + values.len()]);
        self.recount(arena, others(values), removed);
        // SAFETY: the range is within the length; `values` cannot alias this unique run.
        unsafe {
            std::ptr::copy_nonoverlapping(
                values.as_ptr(),
                self.0.wide_ptr_mut(arena).add(start),
                values.len(),
            )
        };
    }

    /// The first value, for native code that writes the run and keeps its count of other
    /// values (the header's others field).
    #[inline]
    pub fn as_mut_ptr(&mut self, arena: &mut ElementArena) -> *mut Value {
        self.0.wide_ptr_mut(arena)
    }
}
