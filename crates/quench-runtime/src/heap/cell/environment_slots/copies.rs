//! Copies of environment slots: a per-iteration copy, and the compaction of a dense copy
//! around the owner most of its slots share.

use super::*;

impl EnvironmentSlots {
    /// `dense` stored sparsely around the owner most of its slots share, when it reaches
    /// `SPARSE_CLONE_MIN_SLOTS` and the sparse words are fewer; a copy that owns most of its
    /// slots stays dense, whose reads need no search.
    pub(in crate::heap::cell) fn compacted(
        dense: super::super::thin_slice::ThinBoxSlice<EnvironmentSlot, ENVIRONMENT_PREFIX_WORDS>,
    ) -> Option<Self> {
        let len = dense.len();
        if len < SPARSE_CLONE_MIN_SLOTS {
            return Some(Self(dense));
        }
        let mut owners: Vec<(Value, usize)> = Vec::new();
        for slot in dense.iter() {
            if let EnvironmentSlotState::Shared(owner) = slot.state() {
                match owners.iter_mut().find(|(candidate, _)| *candidate == owner) {
                    Some((_, count)) => *count += 1,
                    None => owners.push((owner, 1)),
                }
            }
        }
        let Some((owner, sharing)) = owners.into_iter().max_by_key(|(_, count)| *count) else {
            return Some(Self(dense));
        };
        let listed = len - sharing;
        if SPARSE_ENTRIES_START + listed * SPARSE_ENTRY_WORDS >= len {
            return Some(Self(dense));
        }
        let shared = Value::shared_environment_slot(owner);
        let unshared = dense
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.0 != shared)
            .map(|(index, slot)| (index, *slot));
        Self::sparse_copy(len, shared, listed, unshared)
    }

    /// The sparse storage of a `len`-slot copy that shares `shared` everywhere but in `listed`,
    /// the `listed_len` slots of `listed` in ascending index order, each with its index.
    fn sparse_copy(
        len: usize,
        shared: Value,
        listed_len: usize,
        listed: impl Iterator<Item = (usize, EnvironmentSlot)>,
    ) -> Option<Self> {
        let mut words = Vec::with_capacity(SPARSE_ENTRIES_START + listed_len * SPARSE_ENTRY_WORDS);
        words.push(EnvironmentSlot(Value::environment_index(
            u32::try_from(len).ok()?,
        )));
        words.push(EnvironmentSlot(shared));
        for (index, slot) in listed {
            words.push(EnvironmentSlot(Value::environment_index(
                u32::try_from(index).ok()?,
            )));
            words.push(slot);
        }
        let mut storage =
            super::super::thin_slice::ThinBoxSlice::from_exact_iter(words.into_iter());
        storage.mark();
        Some(Self(storage))
    }

    /// `iteration_copy` of a dense source: every slot shares with its current owner, then the
    /// fresh and reset ones own.
    fn dense_iteration_copy(
        &self,
        environment: Value,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
        owned_value: impl Fn(Value, usize) -> Option<Value>,
    ) -> Option<Self> {
        // Every slot shares with its current owner, then the fresh and reset ones own: one
        // copy of the words, then a select per word (a shared word names its owner already).
        let shared = EnvironmentSlot::shared(environment);
        let mut copy = super::super::thin_slice::ThinBoxSlice::from_slice(&self.0);
        for slot in copy.iter_mut() {
            if !slot.0.is_shared_environment_slot() {
                *slot = shared;
            }
        }
        for &slot in fresh {
            let index = usize::from(slot);
            let Some(source) = self.0.get(index) else {
                continue;
            };
            copy[index] = EnvironmentSlot::owned(match source.state() {
                EnvironmentSlotState::Owned(value) => value,
                EnvironmentSlotState::Shared(owner) => owned_value(owner, index)?,
            });
        }
        for slot in reset.iter() {
            if let Some(target) = copy.get_mut(usize::from(slot)) {
                *target = EnvironmentSlot::owned(Value::UNDEFINED);
            }
        }
        return Self::compacted(copy);
    }

    /// The slots of a per-iteration copy of `environment`, which holds these slots: a `reset`
    /// slot is `undefined`, a `fresh` slot owns its current value (`owned_value` reads a
    /// shared slot from its owner), and every other slot shares with the slot's current
    /// owner. The copy's default owner is the one most slots share, so a copy of a copy
    /// stays sparse, and a sparse source is copied through the slots it lists and the
    /// fresh and reset ones alone. `fresh` and `reset` are sorted.
    pub(crate) fn iteration_copy(
        &self,
        environment: Value,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
        owned_value: impl Fn(Value, usize) -> Option<Value>,
    ) -> Option<Self> {
        let len = self.len();
        let copy_slot = |index: usize| -> Option<EnvironmentSlot> {
            let slot = u16::try_from(index).ok()?;
            if reset.contains(slot) {
                return Some(EnvironmentSlot::owned(Value::UNDEFINED));
            }
            let fresh = fresh.binary_search(&slot).is_ok();
            Some(match self.state(index)? {
                EnvironmentSlotState::Owned(value) if fresh => EnvironmentSlot::owned(value),
                EnvironmentSlotState::Owned(_) => EnvironmentSlot::shared(environment),
                EnvironmentSlotState::Shared(owner) if fresh => {
                    EnvironmentSlot::owned(owned_value(owner, index)?)
                }
                EnvironmentSlotState::Shared(owner) => EnvironmentSlot::shared(owner),
            })
        };
        let Some((_, owner)) = self.sparse() else {
            return self.dense_iteration_copy(environment, fresh, reset, &owned_value);
        };
        let shared = Value::shared_environment_slot(owner);
        let listed = self.listed_copy_slots(len, shared, fresh, reset, &copy_slot)?;
        if SPARSE_ENTRIES_START + listed.len() * SPARSE_ENTRY_WORDS >= len {
            return super::super::thin_slice::ThinBoxSlice::try_from_fn(len, copy_slot).map(Self);
        }
        let listed_len = listed.len();
        Self::sparse_copy(len, shared, listed_len, listed.into_iter())
    }

    /// The slots a sparse copy lists: each index below `len` that is fresh, reset, or listed by
    /// this sparse source, with the slot `copy_slot` gives it, unless that slot is `shared`.
    fn listed_copy_slots(
        &self,
        len: usize,
        shared: Value,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
        copy_slot: &impl Fn(usize) -> Option<EnvironmentSlot>,
    ) -> Option<Vec<(usize, EnvironmentSlot)>> {
        // Every slot the source does not list shares with its owner, as the copy's do unless
        // they are fresh or reset. Each list is ascending (sparse entries by position, `fresh`
        // and `reset` sorted), so their union is merged, never sorted.
        let mut indexes = merge_ascending(
            merge_ascending(
                self.sparse_indexes(),
                fresh.iter().map(|&slot| usize::from(slot)),
            )
            .into_iter(),
            reset.iter().map(usize::from),
        );
        indexes.truncate(indexes.partition_point(|&index| index < len));
        let mut listed = Vec::with_capacity(indexes.len());
        for index in indexes {
            let slot = copy_slot(index)?;
            if slot.0 != shared {
                listed.push((index, slot));
            }
        }
        Some(listed)
    }
}
