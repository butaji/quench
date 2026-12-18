//! The double kind: backings whose words are the bits of Numbers.

use super::*;

impl ArrayElements {
    /// Whether this wide backing, which this array alone owns, may become double on its
    /// first non-int32 Number: never one made generic from an encoded backing (`KEEP_WIDE`),
    /// nor one with front room a front removal dropped (`BIASED`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn takes_double(&self, arena: &impl RunRead<HeaderView>) -> bool {
        arena.header(self.run).capacity_word() & (KEEP_WIDE | BIASED) == 0 && double_elements()
    }

    /// Turns a wide backing of int32 values alone (`holds_only_int32`), which this array
    /// owns alone, into a double one in place: each value's word becomes its double's bits.
    /// The words stop being `Value`s, so the running lane's array storage proofs, which read
    /// and write them as such, retire first (`DOUBLE_LEN`).
    #[cold]
    #[inline(never)]
    pub(super) fn enter_double(&mut self, arena: &mut ElementArena) {
        debug_assert!(self.is_unique(arena) && self.others_count(arena) == 0);
        super::super::array_proofs::retire_array_storage_proofs();
        let words = self.wide_ptr_mut(arena).cast::<u64>();
        for index in 0..self.len(arena) {
            // SAFETY: the run holds `len` initialized int32 values, this array's own.
            unsafe {
                let value = Value::from_bits(words.add(index).read());
                words
                    .add(index)
                    .write(double_word(value.as_number().unwrap_or(f64::NAN)));
            }
        }
        let header = arena.header_mut(self.run);
        header.len |= DOUBLE_LEN;
        header.others = 0;
    }

    /// Makes a double backing of holes alone, which this array owns alone, wide in place: a hole
    /// is `Value::DELETED`'s word in both kinds and `others` counts every hole in both, so the run's
    /// words already are its wide values and only the kind changes, marked `KEEP_WIDE` as a wide
    /// copy is (`widened`). `new Array(n)` then takes its first non-Number with no copy. The words
    /// stop being doubles' bits, so the running lane's array storage proofs retire first, as
    /// `enter_double`'s do. `false` changes nothing: any element present.
    pub(super) fn leave_double_holes(&mut self, arena: &mut ElementArena) -> bool {
        let view = self.view(arena);
        if view.encoding() != Encoding::Double || view.len() == 0 || view.others() as usize != view.len() {
            return false;
        }
        super::super::array_proofs::retire_declined_array_proofs();
        let header = arena.header_mut(self.run);
        header.len &= !DOUBLE_LEN;
        header.capacity |= KEEP_WIDE;
        true
    }

    /// `length` holes as a double backing of one owner (`double_elements`): `new Array(n)`,
    /// whose Numbers then store and load as their own bits. A hole is `Value::DELETED`'s
    /// word, which a double backing holds and `others` counts, so a hole still reads
    /// `undefined`; any other value stored into it widens the backing first (`make_mut`).
    pub(crate) fn double_holes(arena: &mut ElementArena, length: usize) -> Self {
        let elements = Self::from_fn(arena, length, |_| Value::DELETED);
        if length == 0 || !double_elements() {
            return elements;
        }
        // The run is this array's alone, every one of its `length` words a hole, which `others`
        // already counts, and no value is a heap reference.
        let header = arena.header_mut(elements.run);
        header.len |= DOUBLE_LEN;
        header.others = length as u32;
        elements
    }

    /// An empty double backing of one owner with room for its first appends, where backings
    /// take the double kind (`double_elements`); the shared empty run where they do not.
    /// A TypeScript `number[]` binding's empty literal starts with it (`Vm::make_array`).
    pub(crate) fn double_with_room_origin(arena: &mut ElementArena, one_based: bool) -> Self {
        if !double_elements() {
            return if one_based {
                Self::new_one_based()
            } else {
                Self::new()
            };
        }
        let elements = Self::allocate(arena, MIN_GROWN_CAPACITY, 0);
        let origin = if one_based { Origin::One } else { Origin::Zero };
        arena.header_mut(elements.run).len = DOUBLE_LEN | origin.header_bits();
        elements
    }

    /// Appends the Number `value` to a double backing this array alone owns, or to an empty
    /// or all-int32 one that `value` (not an int32) turns double, growing as `reserve` does.
    /// `false` changes nothing: the caller appends as to any backing, which makes a double
    /// one generic first. Answers the capacity it grew by through `grown`.
    pub(crate) fn push_double(
        &mut self,
        arena: &mut ElementArena,
        value: Value,
        grown: &mut usize,
    ) -> bool {
        let Some(number) = value.as_number() else {
            return false;
        };
        if !self.prepare_double_append(arena, value, grown) {
            return false;
        }
        let len = self.len(arena);
        if len == self.capacity(arena) {
            let before = self.capacity(arena);
            // SAFETY: `UniqueElements` is a transparent wrapper; growth copies every word and
            // this array owns the run alone.
            unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.grow_for(arena, len + 1);
            *grown += self.capacity(arena) - before;
        }
        // SAFETY: below the capacity of a double backing this array alone owns.
        unsafe { self.double_ptr_mut(arena).add(len).write(double_word(number)) };
        arena.header_mut(self.run).len += 1;
        true
    }

    fn prepare_double_append(&mut self, arena: &mut ElementArena, value: Value, grown: &mut usize) -> bool {
        let one_based = self.is_one_based(arena);
        if one_based && !value.is_double() {
            return false;
        }
        if self.is_double(arena) {
            return self.owner_count(arena) == 1;
        }
        if value.is_tagged() || !double_elements() {
            return false;
        }
        if self.capacity(arena) == 0 {
            let fresh = Self::double_with_room_origin(arena, one_based);
            self.replace_run(arena, fresh);
            *grown = MIN_GROWN_CAPACITY;
            true
        } else if self.can_enter_double(arena, one_based) {
            self.enter_double(arena);
            true
        } else {
            false
        }
    }

    fn can_enter_double(&self, arena: &impl RunRead<HeaderView>, one_based: bool) -> bool {
        !one_based
            && self.is_unique(arena)
            && self.others_count(arena) == 0
            && self.takes_double(arena)
    }

    /// Room for `additional` more words in a double backing this array alone owns, grown as
    /// `UniqueElements::reserve` grows: the flag and the hole count stay, as a native
    /// append into the room then needs (`Vm::reserve_native_array_append`).
    pub fn reserve_double(&mut self, arena: &mut ElementArena, additional: usize) {
        assert!(
            self.is_double(arena) && self.owner_count(arena) == 1,
            "double room in a backing of its own"
        );
        let required = self
            .len(arena)
            .checked_add(additional)
            .expect("array backing overflow");
        if required > self.capacity(arena) {
            // SAFETY: as in `push_double`.
            unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.grow_for(arena, required);
        }
    }

    /// Copies this double backing, which several arrays share, as another double one this
    /// array alone owns: a word copy, the hole count kept. The words stop being reachable
    /// through the old backing alone, so the running lane's proofs retire first.
    #[cold]
    #[inline(never)]
    pub(super) fn copy_double(&mut self, arena: &mut ElementArena) {
        debug_assert!(self.is_double(arena) && self.owner_count(arena) != 1);
        super::super::array_proofs::retire_array_storage_proofs();
        let view = self.view(arena);
        let (len, capacity) = (view.len(), view.capacity());
        let copy = Self::allocate(arena, capacity, len);
        let source = self.double_ptr(arena);
        let target = copy.wide_ptr_mut(arena);
        for index in 0..len {
            // SAFETY: the source holds `len` double words, the copy `len` slots.
            unsafe {
                let word = source.add(index).read();
                target.add(index).write(Value::from_bits(word));
            }
        }
        let header = arena.header_mut(copy.run);
        header.len |= DOUBLE_LEN | view.origin().header_bits();
        header.others = view.others();
        self.replace_run(arena, copy);
    }
}
