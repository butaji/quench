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
    pub(crate) fn write_snapshot(&self, writer: &mut crate::snapshot::Writer) {
        // Slot owners and representations are derived where they are kept (`Heap::track_slot_representations`).
        let Self {
            values: _,
            free: _,
            released_values,
            shape_lengths,
            shape_chains: _,
            chain_owners: _,
            owner_types: _,
            owner_referents: _,
            departed_shapes: _,
            tracking: _,
            dictionaries: _,
            free_dictionaries: _,
            nursery: _,
            settled_values: _,
            widened_shapes: _,
            reservations: _,
            reservation_cycle: _,
            owner_epoch: _,
            prototype_shape_mutations: _,
        } = self;
        writer.values(&self.values);
        self.write_snapshot_free_runs(writer);
        writer.len(*released_values);
        writer.u32s(shape_lengths);
        self.write_dictionaries(writer);
    }

    fn write_snapshot_free_runs(&self, writer: &mut crate::snapshot::Writer) {
        for bucket in 0..BUCKETS {
            writer.u32s(&self.free_starts(bucket));
        }
    }

    /// The dictionaries a snapshot keeps: the live ones by ascending id, each one's entries by
    /// key, then the free ids and the next id to allocate.
    fn write_dictionaries(&self, writer: &mut crate::snapshot::Writer) {
        let live = || {
            self.dictionaries
                .iter()
                .enumerate()
                .filter_map(|(id, entries)| Some((id as u32, entries.as_ref()?)))
        };
        writer.len(live().count());
        for (id, entries) in live() {
            writer.u32(id);
            writer.len(entries.len());
            for (key, value) in entries {
                writer.u32(*key);
                writer.value(*value);
            }
        }
        writer.u32s(&self.free_dictionaries);
        writer.u32(self.dictionaries.len() as u32);
    }

    /// The dictionary table a snapshot keeps (`write_dictionaries`) and its free ids. The ids are
    /// dense, so the table's length is the live count plus the free count.
    fn read_dictionaries(
        reader: &mut crate::snapshot::Reader<'_>,
    ) -> crate::snapshot::SnapshotResult<(Vec<Option<super::Dictionary>>, Vec<u32>)> {
        let live = crate::snapshot::read_list(reader, |reader| {
            let id = reader.u32()?;
            let entries =
                crate::snapshot::read_list(reader, |reader| Ok((reader.u32()?, reader.value()?)))?;
            Ok((id, entries))
        })?;
        let free = reader.u32s()?;
        let next = reader.u32()? as usize;
        Ok((Self::dictionary_slots(live, next, free.len())?, free))
    }

    fn dictionary_slots(
        live: Vec<(u32, Vec<(u32, Value)>)>,
        next: usize,
        free: usize,
    ) -> crate::snapshot::SnapshotResult<Vec<Option<super::Dictionary>>> {
        if live.len() + free != next {
            return Err(crate::snapshot::SnapshotError(
                "invalid snapshot dictionaries".into(),
            ));
        }
        let mut slots: Vec<Option<super::Dictionary>> = Vec::new();
        slots.resize_with(next, || None);
        for (id, entries) in live {
            let slot = slots
                .get_mut(id as usize)
                .filter(|slot| slot.is_none())
                .ok_or_else(|| {
                    crate::snapshot::SnapshotError("invalid snapshot dictionary id".into())
                })?;
            *slot = Some(entries.into_iter().collect());
        }
        Ok(slots)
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
        let (dictionaries, free_dictionaries) = Self::read_dictionaries(reader)?;
        let mut arena = Self::default();
        arena.values = values;
        arena.free = lists;
        arena.released_values = released_values;
        arena.shape_lengths = shape_lengths;
        arena.dictionaries = dictionaries;
        arena.free_dictionaries = free_dictionaries;
        Ok(arena)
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
