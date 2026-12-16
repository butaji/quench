//! Value arena storage: allocation and capacity.

use super::*;
use quench_edge::ShapeId;

impl ValueArena {
    /// Grows `vector` to the next size class. A young run's owner is a newborn
    /// object (`Nursery`), so its next range is a young run too: grown in place when it ends
    /// the young range, as a new object's runs mostly do while its constructor adds
    /// properties, else bumped. An ordinary range for it left the young one dead in the
    /// nursery until the collection, and pushed the arena's end past the nursery's.
    ///
    /// `want` is the capacity an add that moves the run predicts for it. A young run takes it
    /// in one jump where the nursery has the room, and reserves the tail past the class
    /// (`Reservation`), so the adds up to `want` append in place. An ordinary run takes the
    /// next class alone: its capacity is a fact of its length (`ordered_capacity`), so a tail
    /// it could not release would be lost to the free lists.
    #[inline(never)]
    pub(super) fn grow(&mut self, vector: &mut ValueVec, max_start: usize, want: usize) {
        assert!(!vector.is_narrow(), "growth widens a narrow vector first");
        let len = self.len(*vector);
        let capacity = self.capacity(*vector);
        let class = grown_capacity(capacity, capacity + 1, GrowthPolicy::SizeClass);
        let young = self.holds_young_run(*vector);
        // A reserved run (`Reservation`) takes the next class from its reservation.
        if young && self.reserved_room(*vector, capacity + 1) {
            return;
        }
        let in_place = young && vector.start() + capacity == self.nursery.top;
        let (next, predicted) = self.grown_target(*vector, in_place, young, class, want);
        if in_place && self.bump_in_nursery(*vector, next, class) {
            return;
        }
        if !young && self.can_extend_at_end(*vector, capacity, next) {
            if self.allocate_fresh(next - capacity, max_start).is_none() {
                self.grow_to_dictionary(vector, len);
            }
            return;
        }
        self.move_to_run(vector, young, next, class, predicted, max_start);
    }

    /// Moves `vector` to a new range of `next` values (`take_run`), reserving the predicted tail where `predicted`, or
    /// gives it up for a dictionary where no range can hold it.
    fn move_to_run(
        &mut self,
        vector: &mut ValueVec,
        young: bool,
        next: usize,
        class: usize,
        predicted: bool,
        max_start: usize,
    ) {
        let len = self.len(*vector);
        let Some(start) = self.take_run(young, next, max_start) else {
            self.grow_to_dictionary(vector, len);
            return;
        };
        if predicted {
            self.reserve_predicted_run(start, next, class);
        }
        self.relocate_values(*vector, start, len);
        vector.start = start as u32 | (vector.start & !START_MASK);
    }

    /// An ordinary run at the arena end can take just the class delta.
    /// Prefer an already released run of the requested class to new words.
    fn can_extend_at_end(&self, vector: ValueVec, capacity: usize, next: usize) -> bool {
        capacity != 0
            && vector.start() + capacity == self.values.len()
            && self.free[Self::bucket(next)].is_empty()
    }

    /// The capacity a grow takes, and whether it is the predicted `want` (`predicted`): the
    /// predicted tail is bumped from the nursery's room only, so it never grows the arena.
    fn grown_target(
        &self,
        vector: ValueVec,
        in_place: bool,
        young: bool,
        class: usize,
        want: usize,
    ) -> (usize, bool) {
        let room = if in_place {
            vector.start()
        } else {
            self.nursery.top
        };
        let predicted = young && want > class && room + want <= self.nursery.end;
        (if predicted { want } else { class }, predicted)
    }

    /// Extends the young run of `vector` in place to `next` values when the nursery has the
    /// room past it, and reserves the predicted tail (`reserve_predicted_run`).
    fn bump_in_nursery(&mut self, vector: ValueVec, next: usize, class: usize) -> bool {
        if vector.start() + next > self.nursery.end {
            return false;
        }
        self.nursery.top = vector.start() + next;
        self.reserve_predicted_run(vector.start(), next, class);
        true
    }

    /// A new range of `next` values: a young run from the nursery, else an ordinary one.
    fn take_run(&mut self, young: bool, next: usize, max_start: usize) -> Option<usize> {
        if young {
            self.young_run(next)
        } else {
            self.allocate(next, max_start)
        }
    }

    /// Moves the first `len` values of `vector` to `start`, releasing its old range.
    fn relocate_values(&mut self, vector: ValueVec, start: usize, len: usize) {
        if len != 0 {
            self.values
                .copy_within(vector.start()..vector.start() + len, start);
            self.release(vector);
        }
    }

    /// Gives `vector` up for a dictionary of its `len` values when no range can hold them.
    fn grow_to_dictionary(&mut self, vector: &mut ValueVec, len: usize) {
        let values = if self.has_compact_range(*vector) {
            self.values[vector.start()..vector.start() + len].to_vec()
        } else {
            vec![Value::UNDEFINED; len]
        };
        self.release(*vector);
        let id = self.allocate_dictionary(values);
        vector.use_dictionary(id);
    }

    /// Records the young run at `start` as `capacity` values long, past its `class`, so its owner
    /// appends in place up to that length (`reserved_room`). The tail is the owner's alone until
    /// the young cycle ends, which `forget_reservations` marks, and an entry another run evicts
    /// only loses that room.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn reserve_predicted_run(&mut self, start: usize, capacity: usize, class: usize) {
        if capacity > class {
            self.reservations[Reservation::index(start)] = Reservation {
                start: start as u32,
                end: (start + capacity) as u32,
                cycle: self.reservation_cycle,
            };
        }
    }

    /// A young run for a new object holding `values`, its unused tail `undefined`, of
    /// their class or, where `slots` exceeds it, reserved for `slots` values
    /// (`young_reserved_run`). `None`, taking nothing, where the nursery lacks the room. Its owner
    /// must be a direct object record, as for every young run.
    #[inline]
    pub(crate) fn young_literal_run(&mut self, values: &[Value], slots: usize) -> Option<u32> {
        let len = values.len();
        let class = capacity_class(len);
        let (start, capacity) = if slots > class {
            (
                self.young_reserved_run(slots)? as usize,
                capacity_class(slots),
            )
        } else {
            (self.young_run(class)?, class)
        };
        self.values[start..start + len].copy_from_slice(values);
        self.values[start + len..start + capacity].fill(Value::UNDEFINED);
        Some(start as u32)
    }

    #[cfg(test)]
    pub(crate) fn migrate_to_dictionary_for_test(&mut self, vector: &mut ValueVec) {
        self.grow(vector, 0, 0);
    }

    pub(crate) fn vector_stats(&self, vector: ValueVec) -> (usize, usize) {
        (self.len(vector), self.capacity(vector))
    }

    /// The address of the first arena value, which a flat run's position offsets
    /// (`staged::Table::PropertyValues`). Valid until the arena grows or compacts.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn values_base(&self) -> *const Value {
        self.values.as_ptr()
    }

    #[inline]
    pub(crate) fn len(&self, vector: ValueVec) -> usize {
        self.shape_lengths[vector.shape().index()] as usize
    }

    #[inline]
    pub(crate) fn assert_shape_length(&self, shape: ShapeId, length: usize) {
        debug_assert_eq!(
            length, self.shape_lengths[shape.index()] as usize,
            "property values must match shape"
        );
    }

    pub(crate) fn capacity(&self, vector: ValueVec) -> usize {
        if vector.has_inline_property_storage() {
            return 0;
        }
        if vector.is_dictionary() {
            return self.dictionary(vector.dictionary_id()).capacity();
        }
        Self::ordered_capacity(vector, self.len(vector))
    }

    /// The capacity of the range of an ordered (neither inline nor dictionary) `vector` of
    /// `len` values: ranges are allocated at the size classes of `capacity_class`, and an
    /// empty vector without a range has none.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn ordered_capacity(vector: ValueVec, len: usize) -> usize {
        // A narrow run's capacity is in words, the class of the words its values fill.
        let len = if vector.is_narrow() {
            narrow_words(len)
        } else {
            len
        };
        match (len, vector.start() != EMPTY_START as usize) {
            (0, false) => 0,
            (0, true) => MIN_CAPACITY,
            (length, _) => capacity_class(length),
        }
    }

    /// Whether `vector` of `len` values still names its storage once its last value is
    /// dropped by a shorter shape: inline values, or an ordered range whose capacity, which
    /// derives from the length, is the same for one value fewer.
    pub(crate) fn drops_last_in_place(vector: ValueVec, len: usize) -> bool {
        vector.has_inline_property_storage()
            || (!vector.is_dictionary()
                && !vector.is_narrow()
                && len > 0
                && Self::ordered_capacity(vector, len - 1) == Self::ordered_capacity(vector, len))
    }

    /// Whether `vector`, an arena vector outside dictionary storage of `len` values, has room
    /// for one more value without moving its range (`push`'s `grow`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn appends_in_place(vector: ValueVec, len: usize) -> bool {
        !vector.is_narrow() && len < Self::ordered_capacity(vector, len)
    }

    /// `push` of `value` to `vector` of `len` values, moving to `shape`, where `appends_in_place`
    /// holds: the store alone.
    ///
    /// # Safety
    /// `vector` is an arena vector outside dictionary storage of `len` values, whose range has
    /// room for one more (`appends_in_place`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn push_in_place(&mut self, vector: ValueVec, len: usize, value: Value) {
        debug_assert!(!vector.has_inline_property_storage() && !vector.is_dictionary());
        debug_assert!(len == self.len(vector) && Self::appends_in_place(vector, len));
        // SAFETY: the range from `start` holds its capacity, past `len`, reserved in `values`.
        unsafe { self.set_flat_at(vector.start(), len, value) };
    }

    /// `push` of `value` to `vector` of `len` values, moving to `shape`, where its reservation
    /// has the room (`reserved_room` of `len + 1`): the store alone.
    ///
    /// # Safety
    /// `vector` is a young arena run outside dictionary storage of `len` values whose
    /// reservation holds the capacity of `len + 1`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn push_reserved(&mut self, vector: ValueVec, len: usize, value: Value) {
        debug_assert!(len == self.len(vector) && self.reserved_room(vector, len + 1));
        // SAFETY: the reservation holds the range from `start` past `len`, reserved in `values`.
        unsafe { self.set_flat_at(vector.start(), len, value) };
    }

    /// A range of `capacity`: a released one of its size class, else, out of line, one past
    /// the arena's end (`allocate_fresh`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn allocate(&mut self, capacity: usize, max_start: usize) -> Option<usize> {
        let bucket = Self::bucket(capacity);
        if let Some(start) = self.pop_free(bucket) {
            self.released_values -= capacity;
            return Some(start as usize);
        }
        self.allocate_fresh(capacity, max_start)
    }

    #[inline(never)]
    pub(super) fn allocate_fresh(&mut self, capacity: usize, max_start: usize) -> Option<usize> {
        let start = self.values.len();
        if start >= max_start {
            return None;
        }
        let required = start.checked_add(capacity)?;
        if !self.values.resize(required) {
            return None;
        }
        Some(start)
    }

    pub(super) fn allocate_dictionary(&mut self, values: Vec<Value>) -> u32 {
        self.insert_dictionary(
            values
                .into_iter()
                .enumerate()
                .map(|(slot, value)| (slot as u32, value)),
        )
    }

    pub(super) fn insert_dictionary(
        &mut self,
        slots: impl IntoIterator<Item = (u32, Value)>,
    ) -> u32 {
        let entries = slots.into_iter().collect();
        if let Some(id) = self.free_dictionaries.pop() {
            self.dictionaries[id as usize] = Some(entries);
            return id;
        }
        let id = u32::try_from(self.dictionaries.len())
            .expect("property dictionary table exhausted");
        assert!(id <= START_MASK, "property dictionary table exhausted");
        self.dictionaries.push(Some(entries));
        id
    }

    /// The entries of the live dictionary `id`.
    pub(super) fn dictionary(&self, id: u32) -> &super::Dictionary {
        self.dictionaries[id as usize]
            .as_ref()
            .expect("object dictionary exists")
    }

    pub(super) fn dictionary_mut(&mut self, id: u32) -> &mut super::Dictionary {
        self.dictionaries[id as usize]
            .as_mut()
            .expect("object dictionary exists")
    }

    /// The free list of a size class (`capacity_class`): `MIN_CAPACITY` and its step first,
    /// then four per doubling, the power of two and the quarter steps above it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn bucket(capacity: usize) -> usize {
        debug_assert_eq!(
            capacity_class(capacity),
            capacity,
            "a range capacity is a size class"
        );
        let bucket = if capacity < CLASS_DOUBLING * MIN_CAPACITY {
            usize::from(capacity != MIN_CAPACITY)
        } else {
            let octave = capacity.ilog2();
            let floor = 1usize << octave;
            FIRST_OCTAVE_BUCKET
                + CLASS_BUCKETS_PER_OCTAVE
                    * (octave - (CLASS_DOUBLING * MIN_CAPACITY).ilog2()) as usize
                + (capacity - floor) / (floor / CLASS_BUCKETS_PER_OCTAVE)
        };
        assert!(bucket < BUCKETS, "property arena bucket overflow");
        bucket
    }

    /// The size class `bucket` holds: the inverse of `bucket`, so a released run's length
    /// follows from its list alone.
    #[inline]
    pub(crate) fn bucket_capacity(bucket: usize) -> usize {
        match bucket {
            0 => MIN_CAPACITY,
            1 => MIN_CAPACITY + MIN_CAPACITY / CLASS_DOUBLING,
            _ => {
                let octave =
                    FIRST_OCTAVE + (bucket - FIRST_OCTAVE_BUCKET) / CLASS_BUCKETS_PER_OCTAVE;
                let floor = 1usize << octave;
                floor
                    + (bucket - FIRST_OCTAVE_BUCKET) % CLASS_BUCKETS_PER_OCTAVE
                        * (floor / CLASS_BUCKETS_PER_OCTAVE)
            }
        }
    }

    /// Gives back the whole pages inside each released run (`return_free_pages`'s contract).
    /// A run's first value links its free list and stays; the values after it are dead, so
    /// every page wholly inside the run is released, and a page that shares a value with a
    /// live range or another run is kept. A run already given back is not given back again
    /// (`FreeRuns::unreleased`).
    pub(crate) fn return_free_pages(&mut self) {
        let bytes = self.values.capacity() * size_of::<Value>();
        if bytes < FREE_PAGES_MIN_BYTES
            || self.released_values * RETURN_PAGES_RELEASED_FACTOR <= self.values.len()
        {
            return;
        }
        for bucket in 0..BUCKETS {
            let list = self.free[bucket];
            if list.unreleased == 0 {
                continue;
            }
            let capacity = Self::bucket_capacity(bucket);
            let mut start = list.head;
            for _ in 0..list.unreleased {
                let next = self.values[start as usize].to_bits() as u32;
                let first = start as usize + 1;
                self.values.release_pages(first, start as usize + capacity);
                start = next;
            }
            self.free[bucket].unreleased = 0;
        }
    }
}
