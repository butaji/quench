//! The double kind: backings whose words are the bits of Numbers.

use super::*;

impl ArrayElements {
    /// Whether this wide backing, which this array alone owns, may become double on its
    /// first non-int32 Number: never one made generic from an encoded backing (`KEEP_WIDE`).
    #[inline(always)]
    pub(super) fn takes_double(&self) -> bool {
        self.header().capacity & (KEEP_WIDE | BIASED) == 0 && double_elements()
    }

    /// Turns a wide backing of int32 values alone (`holds_only_int32`), which this array
    /// owns alone, into a double one in place: each value's word becomes its double's bits.
    /// The words stop being `Value`s, so the running lane's array storage proofs, which read
    /// and write them as such, retire first (`DOUBLE_LEN`).
    #[cold]
    #[inline(never)]
    pub(super) fn enter_double(&mut self) {
        debug_assert!(self.is_unique() && self.header().others == 0);
        super::super::array_proofs::retire_array_storage_proofs();
        let words = self.double_words();
        for index in 0..self.len() {
            // SAFETY: the backing holds `len` initialized int32 values, this array's own.
            unsafe {
                let value = Value::from_bits(words.add(index).read());
                words
                    .add(index)
                    .write(double_word(value.as_number().unwrap_or(f64::NAN)));
            }
        }
        // SAFETY: as above; no value is a hole.
        unsafe {
            let header = self.header.as_ptr();
            (*header).head.len |= DOUBLE_LEN;
            (*header).head.others = 0;
        }
    }

    /// `length` holes as a double backing of one owner (`double_elements`): `new Array(n)`,
    /// whose Numbers then store and load as their own bits. A hole is `Value::DELETED`'s
    /// word, which a double backing holds and `others` counts, so a hole still reads
    /// `undefined`; any other value stored into it widens the backing first (`make_mut`).
    pub(crate) fn double_holes(length: usize) -> Self {
        let elements = Self::from_fn(length, |_| Value::DELETED);
        if length == 0 || !double_elements() {
            return elements;
        }
        // SAFETY: the backing is this array's alone, every one of its `length` words a hole,
        // which `others` already counts, and no value is a heap reference.
        unsafe {
            let header = elements.header.as_ptr();
            (*header).head.len |= DOUBLE_LEN;
            (*header).head.others = length as u32;
        }
        elements
    }

    /// An empty double backing of one owner with room for its first appends, where backings
    /// take the double kind (`double_elements`); the shared empty header where they do not.
    /// A TypeScript `number[]` binding's empty literal starts with it (`Vm::make_array`).
    #[inline]
    pub(crate) fn double_with_room() -> Self {
        Self::double_with_room_origin(false)
    }

    pub(crate) fn double_with_room_origin(one_based: bool) -> Self {
        if !double_elements() {
            return if one_based {
                Self::new_one_based()
            } else {
                Self::new()
            };
        }
        let elements = Self::allocate(MIN_GROWN_CAPACITY, 0);
        // SAFETY: a fresh allocation of one owner, empty.
        unsafe {
            (*elements.header.as_ptr()).head.len =
                DOUBLE_LEN | if one_based { ORIGIN_ONE_LEN } else { 0 }
        };
        elements
    }

    /// Appends the Number `value` to a double backing this array alone owns, or to an empty
    /// or all-int32 one that `value` (not an int32) turns double, growing as `reserve` does.
    /// `false` changes nothing: the caller appends as to any backing, which makes a double
    /// one generic first. Answers the capacity it grew by through `grown`.
    pub(crate) fn push_double(&mut self, value: Value, grown: &mut usize) -> bool {
        let Some(number) = value.as_number() else {
            return false;
        };
        if !self.prepare_double_append(value, grown) {
            return false;
        }
        let len = self.len();
        if len == self.capacity() {
            let before = self.capacity();
            // SAFETY: `UniqueElements` is a transparent wrapper; growth copies the header with
            // its flag and every word, and this array owns the backing alone.
            unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.grow_for(len + 1);
            *grown += self.capacity() - before;
        }
        // SAFETY: below the capacity of a double backing this array alone owns.
        unsafe {
            self.double_words().add(len).write(double_word(number));
            (*self.header.as_ptr()).head.len += 1;
        }
        true
    }

    fn prepare_double_append(&mut self, value: Value, grown: &mut usize) -> bool {
        let one_based = self.is_one_based();
        if one_based && !value.is_double() {
            return false;
        }
        if self.is_double() {
            return self.header().owners == 1;
        }
        if value.is_tagged() || !double_elements() {
            return false;
        }
        if self.capacity() == 0 {
            *self = Self::double_with_room_origin(one_based);
            *grown = MIN_GROWN_CAPACITY;
            true
        } else if self.can_enter_double(one_based) {
            self.enter_double();
            true
        } else {
            false
        }
    }

    fn can_enter_double(&self, one_based: bool) -> bool {
        !one_based && self.is_unique() && self.header().others == 0 && self.takes_double()
    }

    /// Room for `additional` more words in a double backing this array alone owns, grown as
    /// `UniqueElements::reserve` grows: the flag and the hole count stay, as a native
    /// append into the room then needs (`Vm::reserve_native_array_append`).
    pub fn reserve_double(&mut self, additional: usize) {
        assert!(
            self.is_double() && self.header().owners == 1,
            "double room in a backing of its own"
        );
        let required = self
            .len()
            .checked_add(additional)
            .expect("array backing overflow");
        if required > self.capacity() {
            // SAFETY: as in `push_double`.
            unsafe { &mut *(self as *mut Self).cast::<UniqueElements>() }.grow_for(required);
        }
    }

    /// Copies this double backing, which several arrays share, as another double one this
    /// array alone owns: a raw word copy, the hole count kept. The words stop being reachable
    /// through the old backing alone, so the running lane's proofs retire first.
    #[cold]
    #[inline(never)]
    pub(super) fn copy_double(&mut self) {
        debug_assert!(self.is_double() && self.header().owners != 1);
        super::super::array_proofs::retire_array_storage_proofs();
        let (len, capacity, origin) = (self.len(), self.capacity(), self.header().len & ORIGIN_ONE_LEN);
        let copy = Self::allocate(capacity, len);
        let words = self.double_words();
        for index in 0..len {
            // SAFETY: the source holds `len` double words, the copy `len` slots.
            let word = unsafe { words.add(index).read() };
            unsafe { copy.values().add(index).write(Value::from_bits(word)) };
        }
        // SAFETY: a fresh allocation of one owner, its `len` words doubles.
        unsafe {
            let header = copy.header.as_ptr();
            (*header).head.len |= DOUBLE_LEN | origin;
            (*header).head.others = self.header().others;
        }
        *self = copy;
    }
}
