//! Value arena storage: snapshot io.

use super::*;

impl ValueArena {
    /// The current storage for out-of-line object properties.
    ///
    /// Native readers remain confined to no-safepoint execution: reserved storage
    /// keeps its base, but compaction relocates ranges and allocation fallback can
    /// move the buffer. Every derived slot must be checked against `len`.
    pub(crate) fn native_values(&self) -> (*const Value, usize) {
        (self.values.as_ptr(), self.values.len())
    }

    /// The arena as a snapshot keeps it (`crate::snapshot`): storage positions name places in
    /// `values`, so the vector and its free ranges are written as they are.
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut crate::snapshot::Writer,
        runs: impl IntoIterator<Item = (usize, u32, usize)>,
    ) {
        // Slot owners and representations are derived where they are kept (`Heap::track_slot_representations`).
        let Self {
            values: _,
            free: _,
            released_values,
            shape_lengths,
            shape_chains: _,
            chain_owners: _,
            owner_types: _,
            slot_readers: _,
            shape_readers: _,
            tracking: _,
            float: _,
            widened: _,
            dictionaries: _,
            free_dictionaries: _,
            next_dictionary: _,
            nursery: _,
            narrowed_words: _,
            settled_values: _,
            grown_values: _,
            widened_shapes: _,
            reservations: _,
            reservation_cycle: _,
            owner_epoch: _,
        } = self;
        writer.values(&self.tagged_values(runs));
        self.write_free_starts(writer);
        writer.len(*released_values);
        writer.u32s(shape_lengths);
        self.write_dictionaries(writer);
    }

    /// The free ranges a snapshot keeps: each size class's starts, smallest class first.
    fn write_free_starts(&self, writer: &mut crate::snapshot::Writer) {
        for bucket in 0..BUCKETS {
            writer.u32s(&self.free_starts(bucket));
        }
    }

    /// The dictionaries a snapshot keeps: each one's entries by key, then the free ids and the
    /// next id to allocate.
    fn write_dictionaries(&self, writer: &mut crate::snapshot::Writer) {
        writer.len(self.dictionaries.len());
        for (id, entries) in &self.dictionaries {
            writer.u32(*id);
            writer.len(entries.len());
            for (key, value) in entries {
                writer.u32(*key);
                writer.value(*value);
            }
        }
        writer.u32s(&self.free_dictionaries);
        writer.u32(self.next_dictionary);
    }

    /// The arena's words with every word of `runs` (the tracked runs of live objects) in the
    /// encoding of tagged values: a snapshot keeps no owner types, so its restoring runtime reads
    /// every word as tagged until it joins the owners anew and recodes (`Heap::recode_all_slots`).
    pub(super) fn tagged_values(
        &self,
        runs: impl IntoIterator<Item = (usize, u32, usize)>,
    ) -> std::borrow::Cow<'_, [Value]> {
        if !self.float {
            return std::borrow::Cow::Borrowed(&self.values);
        }
        let mut values = self.values.to_vec();
        for (start, shape, len) in runs {
            for slot in 0..len {
                values[start + slot] =
                    decode_slot(self.word_type(shape, slot), values[start + slot]);
            }
        }
        std::borrow::Cow::Owned(values)
    }

    pub(crate) fn read_snapshot(
        reader: &mut crate::snapshot::Reader<'_>,
    ) -> crate::snapshot::SnapshotResult<Self> {
        let values = reader.values()?;
        let mut free: [Vec<u32>; BUCKETS] = [const { Vec::new() }; BUCKETS];
        for bucket in &mut free {
            *bucket = reader.u32s()?;
        }
        let released_values = reader.len()?;
        let mut values: PropertyBuffer = values.into();
        let lists = Self::read_free_lists(&mut values, &free)?;
        let shape_lengths = reader.u32s()?;
        let dictionaries = crate::snapshot::read_list(reader, |reader| {
            let id = reader.u32()?;
            let entries =
                crate::snapshot::read_list(reader, |reader| Ok((reader.u32()?, reader.value()?)))?;
            Ok((id, entries.into_iter().collect()))
        })?
        .into_iter()
        .collect();
        Ok(Self {
            values,
            free: lists,
            released_values,
            shape_lengths,
            dictionaries,
            free_dictionaries: reader.u32s()?,
            next_dictionary: reader.u32()?,
            ..Self::default()
        })
    }

    /// The free lists of a snapshot's released runs, each run's first word linking to the one
    /// before it, as `push_free` writes them.
    fn read_free_lists(
        values: &mut PropertyBuffer,
        free: &[Vec<u32>; BUCKETS],
    ) -> crate::snapshot::SnapshotResult<[FreeRuns; BUCKETS]> {
        let mut lists = [FreeRuns::EMPTY; BUCKETS];
        for (list, starts) in lists.iter_mut().zip(free) {
            // Pushed last to first, so the list pops in the order it was written.
            for &start in starts.iter().rev() {
                if start as usize >= values.len() {
                    return Err(crate::snapshot::SnapshotError(
                        "free run past the arena".into(),
                    ));
                }
                values[start as usize] = Value::from_bits(u64::from(list.head));
                *list = FreeRuns {
                    head: start,
                    len: list.len + 1,
                    unreleased: list.unreleased + 1,
                };
            }
        }
        Ok(lists)
    }
}
