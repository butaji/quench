//! Replacing one element in place where the array owns its backing.

use super::*;

impl ArrayElements {
    /// The first value of the run this array alone owns, which a replacement writes in place;
    /// `None` when shared (or the shared empty run), where a write must copy first (`make_mut`).
    /// Taking it changes no run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn unique_values(&self, arena: &mut ElementArena) -> Option<NonNull<Value>> {
        let unique = self.is_unique(arena);
        // SAFETY: a unique run's values follow its header, so the pointer is not null.
        unique.then(|| unsafe { NonNull::new_unchecked(self.wide_ptr_mut(arena)) })
    }

    /// Replaces the value at `index`, below the length, in place where this array alone owns
    /// its run (`UniqueElements::set`, which keeps the count of other values); `false` changes
    /// nothing where the run is shared. Changes no run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn replace_in_place(&mut self, arena: &mut ElementArena, index: usize, value: Value) -> bool {
        if !self.is_unique(arena) {
            return self.replace_non_unique_in_place(arena, index, value);
        }
        if !self.is_one_based(arena)
            && self.others_count(arena) == 0
            && !value.is_tagged()
            && self.takes_double(arena)
        {
            self.enter_double(arena);
            return self.replace_encoded_in_place(arena, index, value);
        }
        // SAFETY: `UniqueElements` is a transparent wrapper; the run is this array's own.
        unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.set(arena, index, value);
        true
    }

    #[cold]
    #[inline(never)]
    fn replace_non_unique_in_place(&mut self, arena: &mut ElementArena, index: usize, value: Value) -> bool {
        // A shared double run copies as another double one for a Number store: the copy keeps
        // the kind a proved view read, where a wide copy would lose it for good (`KEEP_WIDE`)
        // and every later read would decode a `Value`.
        if self.is_double(arena)
            && self.owner_count(arena) != 1
            && value.as_number().is_some()
            && (!self.is_one_based(arena) || value.is_double())
        {
            self.copy_double(arena);
        }
        self.replace_encoded_in_place(arena, index, value)
    }

    /// `replace_in_place` on an encoded run this array alone owns: a double one takes a Number
    /// and a narrow one a value with a narrow form, and stays so. `false` changes nothing otherwise.
    #[cold]
    pub(super) fn replace_encoded_in_place(&mut self, arena: &mut ElementArena, index: usize, value: Value) -> bool {
        if self.owner_count(arena) != 1 {
            return false;
        }
        if self.is_double(arena) {
            return self.replace_in_double(arena, index, value);
        }
        if !self.is_narrow(arena) {
            return false;
        }
        let Some(narrow) = value.to_narrow() else {
            return false;
        };
        assert!(index < self.len(arena), "array store index out of bounds");
        let old = self.read(arena, index);
        let (added, removed) = (other(value), other(old));
        if added != removed {
            let header = arena.header_mut(self.run);
            header.others = recounted(header.others, added, removed);
        }
        // SAFETY: a narrow run this array alone owns holds `len` narrow values.
        unsafe { self.narrow_ptr_mut(arena).add(index).write(narrow) };
        true
    }

    /// `replace_encoded_in_place` of a double run this array alone owns: a number over a
    /// double, or an int32-only array's holes taking an int32, which turns them to wide holes.
    pub(super) fn replace_in_double(&mut self, arena: &mut ElementArena, index: usize, value: Value) -> bool {
        if self.is_one_based(arena) && !value.is_double() {
            return false;
        }
        let Some(number) = value.as_number() else {
            return false;
        };
        assert!(index < self.len(arena), "array store index out of bounds");
        // Holes alone (`double_holes`, `new Array(n)` not yet written) taking an int32 become the
        // wide holes they were before the double kind: a hole's word is the same in both kinds
        // and `others` counts each hole in both, so only the flag changes. The running lane's
        // proofs read the flag, so they retire first.
        if other(value) == 0 && arena.header(self.run).others() as usize == self.len(arena) {
            super::super::array_proofs::retire_array_storage_proofs();
            arena.header_mut(self.run).len &= !DOUBLE_LEN;
            // SAFETY: `UniqueElements` is a transparent wrapper; the run is now this array's own and wide.
            unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.set(arena, index, value);
            return true;
        }
        // SAFETY: a double run this array alone owns holds `len` words.
        unsafe {
            let word = self.double_ptr_mut(arena).add(index);
            if word.read() == Value::DELETED.to_bits() {
                arena.header_mut(self.run).others -= 1;
            }
            word.write(double_word(number));
        }
        true
    }
}
