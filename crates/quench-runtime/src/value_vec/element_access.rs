//! Value arena storage: element access.

use super::*;

impl ValueArena {
    pub(crate) fn reset(&mut self) {
        self.widened_shapes.clear();
        self.shape_readers.reset();
        self.values.clear();
        self.free = [FreeRuns::EMPTY; BUCKETS];
        self.released_values = 0;
        self.settled_values = 0;
        self.shape_lengths.truncate(1);
        self.shape_lengths[0] = 0;
        self.dictionaries.clear();
        self.free_dictionaries.clear();
        self.next_dictionary = 0;
        self.nursery = Nursery::default();
        self.forget_reservations();
    }

    #[inline(always)]
    pub(crate) fn get(&self, vector: ValueVec, index: usize) -> Option<Value> {
        debug_assert!(!vector.has_inline_property_storage());
        if index >= self.len(vector) {
            return None;
        }
        if vector.is_dictionary() {
            return self
                .dictionaries
                .get(&vector.dictionary_id())
                .and_then(|values| values.get(&(index as u32)))
                .copied();
        }
        if vector.is_narrow() {
            // SAFETY: a narrow vector's run holds its length's values.
            return Some(unsafe { self.narrow_get(vector, index) });
        }
        Some(decode_slot(
            read_type(),
            self.values[vector.start() + index],
        ))
    }

    /// # Safety
    /// `index` must be within the initialized length recorded by `vector`.
    #[inline(always)]
    pub(crate) unsafe fn get_unchecked(&self, vector: ValueVec, index: usize) -> Value {
        debug_assert!(!vector.has_inline_property_storage());
        debug_assert!(index < self.len(vector));
        if vector.is_dictionary() {
            return self.dictionary_get(vector, index);
        }
        if vector.is_narrow() {
            // SAFETY: as below.
            return unsafe { self.narrow_get(vector, index) };
        }
        // SAFETY: caller provides the initialized-range invariant; every
        // vector range was allocated from `values` and remains reserved.
        unsafe { self.get_flat_at(vector.start(), index) }
    }

    /// `get_flat` of the vector whose storage starts at `start` (`ValueVec::start`).
    ///
    /// # Safety
    /// As for `get_flat`: `start` is a live vector's start and `index` one of its values.
    #[inline(always)]
    pub(crate) unsafe fn get_flat_at(&self, start: usize, index: usize) -> Value {
        // SAFETY: the caller's vector range was allocated from `values` and remains reserved.
        decode_slot(read_type(), unsafe {
            *self.values.get_unchecked(start + index)
        })
    }

    /// The value at `index` of the narrow vector `vector` (`NARROW_FORM`).
    ///
    /// # Safety
    /// `vector` is a live narrow vector and `index` one of its values.
    #[inline(always)]
    pub(crate) unsafe fn narrow_get(&self, vector: ValueVec, index: usize) -> Value {
        debug_assert!(vector.is_narrow() && index < self.len(vector));
        // SAFETY: the caller's run was allocated from `values` and remains reserved.
        Value::from_narrow(unsafe { narrow_slot(self.values.as_ptr().add(vector.start()), index) })
    }

    /// Stores the narrow value `narrow` at `index` of the narrow vector `vector`.
    ///
    /// # Safety
    /// As for `narrow_get`.
    #[inline(always)]
    pub(crate) unsafe fn narrow_set(&mut self, vector: ValueVec, index: usize, narrow: u32) {
        debug_assert!(vector.is_narrow() && index < self.len(vector));
        let half = if cfg!(target_endian = "little") {
            index % NARROW_VALUES_PER_WORD
        } else {
            NARROW_VALUES_PER_WORD - 1 - index % NARROW_VALUES_PER_WORD
        };
        // SAFETY: the caller's run was allocated from `values` and remains reserved.
        unsafe {
            self.values
                .as_mut_ptr()
                .add(vector.start() + index / NARROW_VALUES_PER_WORD)
                .cast::<u32>()
                .add(half)
                .write(narrow)
        };
    }

    /// The values of the narrow vector `vector`, decoded: what a store that widens it copies.
    pub(crate) fn narrow_values(&self, vector: ValueVec) -> Vec<Value> {
        // SAFETY: each index is one of the live vector's values.
        (0..self.len(vector))
            .map(|index| unsafe { self.narrow_get(vector, index) })
            .collect()
    }

    #[cold]
    #[inline(never)]
    pub(super) fn dictionary_get(&self, vector: ValueVec, index: usize) -> Value {
        self.dictionaries[&vector.dictionary_id()][&(index as u32)]
    }

    #[cold]
    #[inline(never)]
    pub(super) fn dictionary_set(&mut self, vector: ValueVec, index: usize, value: Value) {
        self.dictionaries
            .get_mut(&vector.dictionary_id())
            .expect("object dictionary exists")
            .insert(index as u32, value);
    }

    pub(crate) fn set(&mut self, vector: ValueVec, index: usize, value: Value) {
        debug_assert!(!vector.has_inline_property_storage());
        assert!(!vector.is_narrow(), "a store widens a narrow vector first");
        assert!(index < self.len(vector));
        if vector.is_dictionary() {
            self.dictionaries
                .get_mut(&vector.dictionary_id())
                .expect("object dictionary exists")
                .insert(index as u32, value);
            return;
        }
        let ty = self.word_type(vector.auxiliary(), index);
        self.values[vector.start() + index] = encode_slot(ty, value);
    }

    /// # Safety
    /// `index` must be within the initialized length recorded by `vector`.
    #[inline(always)]
    pub(crate) unsafe fn set_unchecked(&mut self, vector: ValueVec, index: usize, value: Value) {
        debug_assert!(!vector.has_inline_property_storage());
        debug_assert!(!vector.is_narrow(), "a store widens a narrow vector first");
        debug_assert!(index < self.len(vector));
        if vector.is_dictionary() {
            self.dictionary_set(vector, index, value);
            return;
        }
        // SAFETY: caller provides the same initialized-range invariant as get.
        unsafe {
            self.set_flat_unchecked(
                vector,
                index,
                value,
                self.word_type(vector.auxiliary(), index),
            )
        };
    }

    /// `set_unchecked` of a vector known not to be a dictionary, whose slot's words have the
    /// encoding of `ty` (`word_type`).
    ///
    /// # Safety
    /// As for `set_unchecked`, and `vector` is not a dictionary.
    #[inline(always)]
    pub(crate) unsafe fn set_flat_unchecked(
        &mut self,
        vector: ValueVec,
        index: usize,
        value: Value,
        ty: SlotType,
    ) {
        debug_assert!(!vector.is_dictionary() && !vector.is_narrow());
        // SAFETY: caller provides the same initialized-range invariant as get.
        unsafe { self.set_flat_at(vector.start(), index, value, ty) }
    }

    /// `set_flat_unchecked` of the vector whose storage starts at `start` (`ValueVec::start`).
    ///
    /// # Safety
    /// As for `get_flat_at`.
    #[inline(always)]
    pub(crate) unsafe fn set_flat_at(
        &mut self,
        start: usize,
        index: usize,
        value: Value,
        ty: SlotType,
    ) {
        // SAFETY: the caller's vector range was allocated from `values` and remains reserved.
        unsafe { *self.values.get_unchecked_mut(start + index) = encode_slot(ty, value) }
    }

    /// The address of an initialized flat slot, for a native no-allocation region that holds
    /// the owning object rooted and stores only non-reference values until it exits.
    ///
    /// # Safety
    /// `vector` is a non-inline, non-dictionary vector and `index` is initialized. The caller
    /// must prevent any arena reallocation, collection, or competing access until the pointer
    /// is no longer used.
    #[inline(always)]
    pub(crate) unsafe fn flat_mut_ptr_unchecked(
        &mut self,
        vector: ValueVec,
        index: usize,
    ) -> *mut Value {
        debug_assert!(
            !vector.has_inline_property_storage() && !vector.is_dictionary() && !vector.is_narrow()
        );
        debug_assert!(index < self.len(vector));
        // SAFETY: caller provides the same initialized-range invariant as get.
        unsafe { self.values.as_mut_ptr().add(vector.start() + index) }
    }

    /// The narrow words of the `length` values at `source`, each of which has a narrow form.
    pub(super) fn narrow_words_of(
        &self,
        source: usize,
        length: usize,
    ) -> smallvec::SmallVec<[Value; NARROW_WORDS_INLINE]> {
        (0..narrow_words(length))
            .map(|word| {
                let low = self.values[source + NARROW_VALUES_PER_WORD * word]
                    .to_narrow()
                    .expect("checked narrow");
                let high = if NARROW_VALUES_PER_WORD * word + 1 < length {
                    self.values[source + NARROW_VALUES_PER_WORD * word + 1]
                        .to_narrow()
                        .expect("checked narrow")
                } else {
                    0
                };
                let (first, second) = if cfg!(target_endian = "little") {
                    (low, high)
                } else {
                    (high, low)
                };
                Value::from_bits(u64::from(first) | u64::from(second) << HALF_WORD_BITS)
            })
            .collect()
    }
}
