//! Value arena storage: young generation.

use super::*;

impl ValueArena {
    /// Append `value` past `vector`'s values, which an add of one property makes, moving to
    /// `shape`. Inline: an append that fits its range is the store alone; growing is out of line.
    /// `want` is the capacity the run takes if the add moves it (`grow`), or zero for the next class.
    #[inline(always)]
    pub(crate) fn push(&mut self, vector: &mut ValueVec, value: Value, shape: u32, want: usize) {
        debug_assert!(!vector.has_inline_property_storage());
        assert!(!vector.is_narrow(), "an add widens a narrow vector first");
        let len = self.len(*vector);
        if vector.is_dictionary() {
            self.dictionaries
                .get_mut(&vector.dictionary_id())
                .expect("object dictionary exists")
                .insert(len as u32, value);
            return;
        }
        if len == Self::ordered_capacity(*vector, len) {
            self.grow(vector, MAX_ARENA_START, want);
            if vector.is_dictionary() {
                self.dictionaries
                    .get_mut(&vector.dictionary_id())
                    .expect("object dictionary exists")
                    .insert(len as u32, value);
                return;
            }
        }
        let ty = self.word_type(shape, len);
        self.values[vector.start() + len] = encode_slot(ty, value);
    }

    pub(crate) fn with_values(&mut self, shape: u32, values: &[Value]) -> ValueVec {
        self.assert_shape_length(shape, values.len());
        let mut vector = ValueVec {
            start: EMPTY_START,
            auxiliary: shape,
        };
        if values.is_empty() {
            return vector;
        }
        if let Some(start) = self.run_of(values) {
            vector.start = start;
            self.recode_run(start as usize, shape, values.len());
        } else {
            vector.use_dictionary(self.allocate_dictionary(values.to_vec()));
        }
        vector
    }

    /// A new arena run for an object of `shape`, holding the `len` words of `source`, an arena
    /// vector outside dictionary storage and not narrow. Its words are copied as they are: no value
    /// is decoded or recoded, so the caller proved `encodings_match` for the source and `shape`
    /// under the current `owner_epoch`. `None` once the arena's positions are spent.
    pub(crate) fn copy_run(
        &mut self,
        source: ValueVec,
        len: usize,
        shape: u32,
    ) -> Option<ValueVec> {
        debug_assert!(len > 0 && source.has_compact_range() && !source.is_narrow());
        debug_assert_eq!(self.len(source), len);
        let target = self.allocate(capacity_class(len), MAX_ARENA_START)?;
        let from = source.start();
        self.values.copy_within(from..from + len, target);
        Some(ValueVec {
            start: target as u32,
            auxiliary: shape,
        })
    }

    /// The start of a new arena run holding `values`, of the capacity their count derives
    /// (`ordered_capacity`); `None` once the arena's positions are spent, where storage takes
    /// a dictionary.
    #[inline(always)]
    pub(crate) fn run_of(&mut self, values: &[Value]) -> Option<u32> {
        let start = self.allocate(capacity_class(values.len()), MAX_ARENA_START)?;
        self.values[start..start + values.len()].copy_from_slice(values);
        Some(start as u32)
    }

    /// A young run (`Nursery`) for a new object, holding the first `len` of `values`, whose
    /// values past `len` are `undefined`, as a run's unused values start; `None` once the
    /// arena's positions are spent. Its owner must be a direct object record, whose survival
    /// the sweep shows. The run's whole capacity is copied, as the smallest class and then the
    /// pairs of values each larger class adds (`capacity_class`), moves of fixed size rather
    /// than a copy of variable length, which is a call.
    #[inline(always)]
    pub(crate) fn young_run_padded<const N: usize>(
        &mut self,
        values: &[Value; N],
        len: usize,
        shape: u32,
    ) -> Option<u32> {
        let capacity = capacity_class(len);
        debug_assert!(
            len <= N
                && capacity <= N
                && values[len..].iter().all(|value| *value == Value::UNDEFINED)
        );
        let start = self.young_run(capacity)?;
        let run = &mut self.values[start..start + capacity];
        let (first, mut rest) = run.split_at_mut(MIN_CAPACITY);
        <&mut [Value; MIN_CAPACITY]>::try_from(first)
            .unwrap()
            .copy_from_slice(&values[..MIN_CAPACITY]);
        let mut copied = MIN_CAPACITY;
        while let Some((pair, tail)) = rest.split_first_chunk_mut::<CAPACITY_CLASS_STEP>() {
            *pair = *values[copied..]
                .first_chunk::<CAPACITY_CLASS_STEP>()
                .unwrap();
            copied += CAPACITY_CLASS_STEP;
            rest = tail;
        }
        self.recode_run(start, shape, len);
        Some(start as u32)
    }

    /// A young run for a new object of `shape` holding `values`, its unused tail `undefined`, of
    /// their class or, where `slots` exceeds it, reserved for `slots` values
    /// (`young_reserved_run`). `None`, taking nothing, where the nursery lacks the room. Its owner
    /// must be a direct object record, as for every young run.
    #[inline(always)]
    pub(crate) fn young_literal_run(
        &mut self,
        shape: u32,
        values: &[Value],
        slots: usize,
    ) -> Option<u32> {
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
        self.recode_run(start, shape, len);
        Some(start as u32)
    }

    /// The start of an empty young run reserved for `slots` values (`Reservation`): the run
    /// of a constructor's receiver whose fields its learned count says will reach `slots`,
    /// bumped from the nursery's range whole, so the adds that follow append in place up to
    /// that count (`reserved_room`) where the class of each length would move the run. Its
    /// owner must be a direct object record, as for every young run. `None`, taking nothing,
    /// where the nursery's range lacks the room: a reservation never grows the arena.
    #[inline(always)]
    pub(crate) fn young_reserved_run(&mut self, slots: usize) -> Option<u32> {
        let capacity = capacity_class(slots);
        let start = self.nursery.top;
        if capacity > self.nursery.end - start {
            return None;
        }
        self.nursery.top = start + capacity;
        self.reservations[Reservation::index(start)] = Reservation {
            start: start as u32,
            end: (start + capacity) as u32,
            cycle: self.reservation_cycle,
        };
        Some(start as u32)
    }

    /// Whether `vector`, a young run outside dictionary and narrow storage, may hold `len`
    /// values in place, past the capacity its current length gives it: its reservation
    /// (`young_reserved_run`) still holds, from its start, the whole capacity of `len` values
    /// (`ordered_capacity`), which every later reader takes as the run's.
    #[inline(always)]
    pub(crate) fn reserved_room(&self, vector: ValueVec, len: usize) -> bool {
        if vector.is_narrow()
            || vector.is_dictionary()
            || vector.has_inline_property_storage()
            || !self.holds_young_run(vector)
        {
            return false;
        }
        let start = vector.start();
        let entry = self.reservations[Reservation::index(start)];
        entry.cycle == self.reservation_cycle
            && entry.start as usize == start
            && start + capacity_class(len) <= entry.end as usize
    }

    /// Ends every reservation (`Reservation`): the young runs they name may move or be reused.
    #[inline(always)]
    pub(super) fn forget_reservations(&mut self) {
        self.reservation_cycle = self.reservation_cycle.wrapping_add(1);
    }

    /// A young run of `capacity`, bumped from the nursery's range.
    #[inline(always)]
    pub(super) fn young_run(&mut self, capacity: usize) -> Option<usize> {
        let start = self.nursery.top;
        if capacity <= self.nursery.end - start {
            self.nursery.top = start + capacity;
            return Some(start);
        }
        self.young_run_slow(capacity)
    }

    /// A young run for the elements of a new array of `len` values (`ArrayElements::young`):
    /// a header and the values, bumped from the nursery, which grows as `young_run_slow`
    /// grows it; `None` for an empty array or one longer than `YOUNG_ELEMENTS_MAX`, once the
    /// nursery cannot take the run, or where the arena's values may move as it grows, which
    /// would move the run beneath its array. Never an ordinary run: a young array's death
    /// releases nothing, and the collection it survives copies its elements out
    /// (`ArrayElements::leave_nursery`).
    #[inline(always)]
    pub(crate) fn young_elements(&mut self, len: usize) -> Option<std::ptr::NonNull<Value>> {
        // An empty array holds the shared empty header.
        if len.wrapping_sub(1) >= YOUNG_ELEMENTS_MAX || !self.values.keeps_addresses() {
            return None;
        }
        let capacity = crate::heap::ARRAY_HEADER_VALUES + len;
        let start = self.nursery.top;
        let start = if capacity <= self.nursery.end - start {
            self.nursery.top = start + capacity;
            start
        } else {
            self.grow_nursery(capacity)?
        };
        // SAFETY: the run lies within the arena's initialized values.
        Some(unsafe { std::ptr::NonNull::new_unchecked(self.values.as_mut_ptr().add(start)) })
    }

    /// `young_run` past the nursery's end. A released run of its class comes first: it is
    /// resident already, where the nursery's growth extends the arena. While the free lists
    /// held what a full collection released, a nursery that kept growing extended the arena
    /// past them (acorn-wtb: 43K values more at the peak, 0.4 MB of max RSS). Its owner's
    /// death releases it, as before. Within its range the nursery bumps whatever the free
    /// lists hold: preferring them there let the dead young objects' releases refill them,
    /// and kept new objects off the nursery for good (construct 416 -> 436 Ir). Else a range that ends the arena grows by
    /// `NURSERY_GROWTH`, and an empty one, as a compaction leaves it, starts at the arena's
    /// end; else the run is an ordinary one (`allocate`).
    #[inline(never)]
    pub(super) fn young_run_slow(&mut self, capacity: usize) -> Option<usize> {
        if !self.free[Self::bucket(capacity)].is_empty() {
            return self.allocate(capacity, MAX_ARENA_START);
        }
        self.grow_nursery(capacity)
            .or_else(|| self.allocate(capacity, MAX_ARENA_START))
    }

    /// A young run of `capacity` past the nursery's end, where its range ends the arena and
    /// can grow by `NURSERY_GROWTH`; an empty range, as a compaction leaves it, starts again
    /// at the arena's end.
    #[inline(never)]
    pub(super) fn grow_nursery(&mut self, capacity: usize) -> Option<usize> {
        let tail = self.values.len();
        if self.nursery.end == self.nursery.floor {
            self.nursery = Nursery {
                floor: tail,
                top: tail,
                end: tail,
            };
            self.forget_reservations();
        }
        let end = self.nursery.top + capacity.max(NURSERY_GROWTH);
        // Every young run is written whole before it is read, as a range reused after a young
        // cycle holds the dead runs' values: the range's values are not filled, so only the
        // runs taken make its pages resident (1 MB of `undefined` before, for any program
        // that took one young run: V8-v7 RegExp's harness check).
        if self.nursery.end == tail && end <= MAX_ARENA_START && self.values.extend_unfilled(end) {
            self.nursery.end = end;
            let start = self.nursery.top;
            self.nursery.top = start + capacity;
            return Some(start);
        }
        None
    }

    /// The young runs taken since the last collection, as a sweep reads them beside its
    /// releases.
    #[inline(always)]
    pub(crate) fn young_runs(&self) -> YoungRuns {
        YoungRuns {
            floor: self.nursery.floor,
            top: self.nursery.top,
        }
    }

    /// Whether `vector` holds a young run (`Nursery`).
    #[inline(always)]
    pub(crate) fn holds_young_run(&self, vector: ValueVec) -> bool {
        self.young_runs().hold(vector)
    }

    /// Moves the young run of `vector`, whose owner survives the collection under way, out of
    /// the young range: to a released run of its size class, else down to the nursery's
    /// floor, which rises past it. Survivors must come in the order of their starts, so each
    /// one moved to the floor lands at or below its source.
    pub(crate) fn evacuate_young(&mut self, vector: &mut ValueVec, narrows: bool) {
        debug_assert!(self.holds_young_run(*vector));
        // Survivors land below their sources, perhaps at a reserved run's start.
        self.forget_reservations();
        let length = self.len(*vector);
        let source = vector.start();
        if narrows && length > 0 && self.narrows_to_fewer_words(*vector, length) {
            let mut narrow = *vector;
            narrow.auxiliary |= NARROW_FORM;
            let capacity = Self::ordered_capacity(narrow, length);
            let target = self.young_target(capacity, source);
            // The target lies before the source (a free range or the nursery floor below it),
            // so word `k` is written after values `2k` and `2k + 1` are read only when apart:
            // read the values first.
            let words = self.narrow_words_of(source, length);
            self.values[target..target + words.len()].copy_from_slice(&words);
            self.values[target + words.len()..target + capacity].fill(Value::UNDEFINED);
            narrow.relocate(target);
            *vector = narrow;
            return;
        }
        let capacity = Self::ordered_capacity(*vector, length);
        let target = self.young_target(capacity, source);
        self.values.copy_within(source..source + capacity, target);
        vector.relocate(target);
    }

    /// `vector`, an ordinary run of a plain object whose values all have a narrow form and
    /// fill a smaller class narrow, moved into a released range of the narrow class, its own
    /// range released in turn: what a full collection without compaction does for the runs
    /// it keeps (`Heap::narrow_live_runs`). Without such a range the run narrows in place and
    /// its unused tail is released, where the tail is a class of its own. The arena never
    /// grows for it. `None` changes nothing.
    pub(crate) fn narrow_into_released(&mut self, vector: ValueVec) -> Option<ValueVec> {
        debug_assert!(
            !vector.is_narrow() && !vector.is_dictionary() && !vector.has_inline_property_storage()
        );
        let length = self.len(vector);
        if length == 0 || !self.narrows_to_fewer_words(vector, length) {
            return None;
        }
        let mut narrow = vector;
        narrow.auxiliary |= NARROW_FORM;
        let capacity = Self::ordered_capacity(narrow, length);
        let tail = Self::ordered_capacity(vector, length) - capacity;
        if self.free[Self::bucket(capacity)].is_empty() && capacity_class(tail) != tail {
            return None;
        }
        let words = self.narrow_words_of(vector.start(), length);
        let target = self.narrow_target(vector, capacity, tail);
        self.values[target..target + words.len()].copy_from_slice(&words);
        self.values[target + words.len()..target + capacity].fill(Value::UNDEFINED);
        narrow.relocate(target);
        Some(narrow)
    }

    /// Where the narrow run of `vector` goes: a released range of its narrow class, which the
    /// run's own storage then releases; else the run's place, its `tail` released as a class of
    /// its own.
    fn narrow_target(&mut self, vector: ValueVec, capacity: usize, tail: usize) -> usize {
        match self.pop_free(Self::bucket(capacity)) {
            Some(target) => {
                self.released_values -= capacity;
                self.release_held(vector);
                target as usize
            }
            None => {
                // No released range of the narrow class: the run narrows where it is, and the
                // words it no longer fills go free as a range of their own class.
                let source = vector.start();
                self.push_free(Self::bucket(tail), (source + capacity) as u32);
                self.released_values += tail;
                source
            }
        }
    }

    /// Where a surviving young run of `capacity` words at `source` moves: a free range of its
    /// class, or the nursery floor, which never passes the source.
    pub(super) fn young_target(&mut self, capacity: usize, source: usize) -> usize {
        match self.pop_free(Self::bucket(capacity)) {
            Some(target) => {
                self.released_values -= capacity;
                target as usize
            }
            None => {
                let target = self.nursery.floor;
                debug_assert!(target <= source);
                self.nursery.floor += capacity;
                target
            }
        }
    }

    /// Ends a collection's young cycle once its survivors have left (`evacuate_young`): the
    /// dead young runs are free at once.
    pub(crate) fn finish_young_cycle(&mut self) {
        self.nursery.top = self.nursery.floor;
        self.forget_reservations();
    }

    /// The heap references among a vector's values: the edges a collector traces. Numbers,
    /// other immediates and deleted slots are not references. An empty vector without a range,
    /// as every array without named properties has, is answered inline: a mark visit makes
    /// this call per array (V8-v7 Splay: 2.75M calls a run, ~31 Ir each).
    #[inline(always)]
    pub(crate) fn append_heap_references(&self, vector: ValueVec, output: &mut Vec<Value>) {
        if vector.holds_no_values() {
            return;
        }
        self.append_held_heap_references(vector, output);
    }

    #[inline(never)]
    pub(super) fn append_held_heap_references(&self, vector: ValueVec, output: &mut Vec<Value>) {
        let len = self.len(vector);
        if vector.is_dictionary() {
            let values = &self.dictionaries[&vector.dictionary_id()];
            output.extend(
                (0..len)
                    .filter_map(|slot| values.get(&(slot as u32)).copied())
                    .filter(|value| value.is_heap()),
            );
            return;
        }
        if !self.has_compact_range(vector) {
            return;
        }
        if vector.is_narrow() {
            // SAFETY: each index is one of the live vector's values.
            output.extend(
                (0..len)
                    .map(|index| unsafe { self.narrow_get(vector, index) })
                    .filter(|value| value.is_heap()),
            );
            return;
        }
        output.extend(
            self.values[vector.start()..vector.start() + len]
                .iter()
                .copied()
                .filter(|value| value.is_heap()),
        );
    }

    /// An independent copy of `vector`'s storage: the same shape, integrity and values in a
    /// range or dictionary of its own, so neither owner's release, growth or writes reach the
    /// other. Inline storage lives in its owner's header and an empty vector has no range, so
    /// both are returned as they are.
    pub(crate) fn duplicate(&mut self, vector: ValueVec) -> ValueVec {
        let mut copy = vector;
        if vector.has_inline_property_storage() {
            return copy;
        }
        if vector.is_dictionary() {
            let slots = self.dictionaries[&vector.dictionary_id()].clone();
            copy.use_dictionary(self.insert_dictionary(slots));
            return copy;
        }
        if vector.is_narrow() {
            return self.duplicate_narrow(vector);
        }
        let capacity = self.capacity(vector);
        if capacity == 0 {
            return copy;
        }
        self.duplicate_run(vector, capacity)
    }

    /// The copy of a narrow run: its values as a wide run, or as a dictionary when no range
    /// holds them.
    fn duplicate_narrow(&mut self, vector: ValueVec) -> ValueVec {
        let mut copy = vector;
        // The copy's owner may hold extras or be an array, which take wide runs only.
        let values = self.narrow_values(vector);
        copy.auxiliary &= !NARROW_FORM;
        copy.start = copy.start & !START_MASK | EMPTY_START;
        if !values.is_empty() {
            match self.run_of(&values) {
                Some(start) => copy.start = start | (copy.start & !START_MASK),
                None => copy.use_dictionary(self.allocate_dictionary(values)),
            }
        }
        copy
    }

    /// The copy of a plain run of `capacity` values: a range of its own, or a dictionary when
    /// none can be allocated.
    fn duplicate_run(&mut self, vector: ValueVec, capacity: usize) -> ValueVec {
        let mut copy = vector;
        let len = self.len(vector);
        match self.allocate(capacity, MAX_ARENA_START) {
            Some(start) => {
                self.values
                    .copy_within(vector.start()..vector.start() + len, start);
                copy.relocate(start);
            }
            None => {
                let values = self.decoded_run(vector.start(), len);
                copy.use_dictionary(self.allocate_dictionary(values));
            }
        }
        copy
    }
}
