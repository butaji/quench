//! Replacing one element in place where the array owns its backing.

use super::*;

impl ArrayElements {
    /// The first value of the backing this array alone owns, which a replacement writes in
    /// place (`ArrayElements::replace_through`); `None` when shared (or the shared empty
    /// header), where a write must copy first (`make_mut`). Taking it changes no backing.
    #[inline(always)]
    pub(crate) fn unique_values(&mut self) -> Option<NonNull<Value>> {
        // SAFETY: a unique backing's values follow its header.
        self.is_unique()
            .then(|| unsafe { NonNull::new_unchecked(self.values()) })
    }

    /// Replaces the value at `index`, below the length, in place where this array alone owns
    /// its backing (`UniqueElements::set`, which keeps the count of other values); `false`
    /// changes nothing where the backing is shared. Changes no backing.
    #[inline(always)]
    pub(crate) fn replace_in_place(&mut self, index: usize, value: Value) -> bool {
        if !self.is_unique() {
            return self.replace_non_unique_in_place(index, value);
        }
        if !self.is_one_based()
            && self.header().others == 0
            && !value.is_tagged()
            && self.takes_double()
        {
            self.enter_double();
            return self.replace_encoded_in_place(index, value);
        }
        // SAFETY: `UniqueElements` is a transparent wrapper; the backing is this array's own.
        unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.set(index, value);
        true
    }

    #[cold]
    #[inline(never)]
    fn replace_non_unique_in_place(&mut self, index: usize, value: Value) -> bool {
        // A shared double backing copies as another double one for a Number store: the
        // copy keeps the kind a proved view read, where a wide copy would lose it for
        // good (`KEEP_WIDE`) and every later read would decode a `Value`.
        if self.is_double()
            && self.header().owners != 1
            && value.as_number().is_some()
            && (!self.is_one_based() || value.is_double())
        {
            self.copy_double();
        }
        self.replace_encoded_in_place(index, value)
    }

    /// `replace_in_place` on an encoded backing this array alone owns: a double one takes a
    /// Number and a narrow one a value with a narrow form, and stays so. `false` changes
    /// nothing otherwise.
    #[cold]
    pub(super) fn replace_encoded_in_place(&mut self, index: usize, value: Value) -> bool {
        if self.header().owners != 1 {
            return false;
        }
        if self.is_double() {
            return self.replace_in_double(index, value);
        }
        if !self.is_narrow() {
            return false;
        }
        let Some(narrow) = value.to_narrow() else {
            return false;
        };
        assert!(index < self.len(), "array store index out of bounds");
        let old = self.read(index);
        let (added, removed) = (other(value), other(old));
        // SAFETY: a narrow backing this array alone owns holds `len` narrow values.
        unsafe {
            if added != removed {
                let header = self.header.as_ptr();
                (*header).head.others = recounted((*header).head.others, added, removed);
            }
            self.narrow_values().cast_mut().add(index).write(narrow);
        }
        true
    }

    /// `replace_encoded_in_place` of a double backing this array alone owns: a number over a
    /// double, or an int32-only array's holes taking an int32, which turns them to wide holes.
    pub(super) fn replace_in_double(&mut self, index: usize, value: Value) -> bool {
        if self.is_one_based() && !value.is_double() {
            return false;
        }
        let Some(number) = value.as_number() else {
            return false;
        };
        assert!(index < self.len(), "array store index out of bounds");
        // Holes alone (`double_holes`, `new Array(n)` not yet written) taking an int32 become
        // the wide holes they were before the double kind: a hole's word is the same in both
        // kinds and `others` counts each hole in both, so only the flag changes. An int32-only
        // array then reads its elements as `Value`s, as every native element read does, rather
        // than boxing a double per read; its first other Number still turns it double once it
        // holds no hole (`replace_in_place`). The running lane's proofs read the flag, so they
        // retire first.
        if other(value) == 0 && self.header().others as usize == self.len() {
            super::super::array_proofs::retire_array_storage_proofs();
            // SAFETY: a backing this array alone owns, every one of its `len` words a hole.
            unsafe { (*self.header.as_ptr()).head.len &= !DOUBLE_LEN };
            // SAFETY: `UniqueElements` is a transparent wrapper; the backing is now this array's own and wide.
            unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.set(index, value);
            return true;
        }
        // SAFETY: a double backing this array alone owns holds `len` words.
        unsafe {
            let word = self.double_words().add(index);
            if word.read() == Value::DELETED.to_bits() {
                (*self.header.as_ptr()).head.others -= 1;
            }
            word.write(double_word(number));
        }
        true
    }

    #[cfg(test)]
    /// `UniqueElements::set` through the first value a unique backing gave
    /// (`unique_values`): the count of other values in its header keeps the write.
    ///
    /// # Safety
    /// `values` is the first value of a backing its array still owns alone, and `index` is
    /// below its length.
    #[inline(always)]
    pub(crate) unsafe fn replace_through(values: NonNull<Value>, index: usize, value: Value) {
        // SAFETY: the caller's contract; the header precedes the values in the allocation.
        unsafe { crate::staged::elements::concrete_replace_element(values.as_ptr(), index, value) }
    }
}
