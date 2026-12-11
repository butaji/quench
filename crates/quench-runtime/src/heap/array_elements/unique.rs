//! Writes to a unique backing: element stores, fills, copies and reversal.

use super::*;

impl UniqueElements {
    #[inline]
    pub(super) fn set_others(&mut self, others: u32) {
        if self.0.capacity() != 0 {
            // SAFETY: a unique backing with a capacity is this array's own allocation.
            unsafe { (*self.0.header.as_ptr()).head.others = others };
        }
    }

    /// Counts `added` other values in and `removed` out.
    #[inline(always)]
    pub(super) fn recount(&mut self, added: u32, removed: u32) {
        if added != removed {
            self.set_others(recounted(self.0.header().others, added, removed));
        }
    }

    /// Writes `value` at `index`, below the length.
    #[inline(always)]
    pub(crate) fn set(&mut self, index: usize, value: Value) {
        assert!(index < self.0.len(), "array store index out of bounds");
        self.recount(other(value), other(self[index]));
        // SAFETY: the index is below the length of this unique backing.
        unsafe { self.0.values().add(index).write(value) };
    }

    /// `value` at every index of `range`, counting the others it overwrites. The count of others
    /// the range holds is known without a scan when the backing counts none, or when the range is
    /// the whole backing and its count is known; then the range is a plain slice fill. Otherwise
    /// one pass counts the others it overwrites and stores `value` over them.
    pub(crate) fn fill(&mut self, range: std::ops::Range<usize>, value: Value) {
        assert!(
            range.start <= range.end && range.end <= self.0.len(),
            "array fill out of bounds"
        );
        let added = other(value) * range.len() as u32;
        let counted = self.0.header().others;
        let known = if counted == 0 {
            Some(0)
        } else if counted != OTHERS_UNKNOWN && range.start == 0 && range.end == self.0.len() {
            Some(counted)
        } else {
            None
        };
        // SAFETY: the range is within the length of this unique backing, which owns its values.
        let slots = unsafe {
            std::slice::from_raw_parts_mut(self.0.values().add(range.start), range.len())
        };
        let removed = match known {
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
        };
        self.recount(added, removed);
    }

    /// Reverses the values and returns `true`, unless one is a hole (`Value::DELETED`): then nothing
    /// changes and this returns `false`. The count of other values is unchanged. A hole counts as
    /// other, so an exact count of zero proves there is none and the scan is skipped.
    #[inline]
    pub(crate) fn reverse_unless_holed(&mut self) -> bool {
        // SAFETY: a unique backing is wide; its first `len` values are initialized.
        let values = unsafe { std::slice::from_raw_parts_mut(self.0.values(), self.0.len()) };
        if !self.0.holds_no_hole() && values.iter().any(|value| value.is_deleted()) {
            return false;
        }
        values.reverse();
        true
    }

    /// `values` at the indices from `start`.
    pub(crate) fn copy_from(&mut self, start: usize, values: &[Value]) {
        assert!(
            start + values.len() <= self.0.len(),
            "array copy out of bounds"
        );
        self.recount(others(values), others(&self[start..start + values.len()]));
        // SAFETY: the range is within the length; `values` cannot alias this unique backing.
        unsafe {
            std::ptr::copy_nonoverlapping(values.as_ptr(), self.0.values().add(start), values.len())
        };
    }

    /// The first value, for native code that writes the backing and keeps its count of
    /// other values (`OTHERS_FROM_VALUES`).
    #[inline]
    pub fn as_mut_ptr(&mut self) -> *mut Value {
        self.0.values()
    }
}

impl std::ops::Deref for UniqueElements {
    type Target = [Value];

    #[inline(always)]
    fn deref(&self) -> &[Value] {
        debug_assert!(!self.0.is_encoded());
        // SAFETY: a unique backing is wide; its first `len` values are initialized.
        unsafe { std::slice::from_raw_parts(self.0.values(), self.0.len()) }
    }
}

impl Extend<Value> for UniqueElements {
    fn extend<I: IntoIterator<Item = Value>>(&mut self, values: I) {
        let values = values.into_iter();
        self.reserve(values.size_hint().0);
        for value in values {
            self.push(value);
        }
    }
}
