//! Making environment runs: from values, from a window's captured locals, and as the per-iteration
//! copy of a run. A copy is planned from the arena's read-only state (`SlotCopy`: dense, or sparse
//! around the owner most of its slots share) and committed to the arena in a second step, so a
//! planner may read other environments while the copy is being made.

use super::slots::{SPARSE_CLONE_MIN_SLOTS, SPARSE_ENTRIES_START, SPARSE_ENTRY_WORDS, as_slots_mut};
use super::slots::EnvironmentRead;
use super::{EnvironmentRun, EnvironmentRuns};
use crate::bytecode::Resets;
use crate::heap::cell::{EnvironmentSlot, EnvironmentSlotState, merge_ascending};
use crate::value::Value;

/// A planned run: what `EnvironmentRuns::commit` allocates.
pub(crate) enum SlotCopy {
    /// Every slot, one word each.
    Dense(Vec<EnvironmentSlot>),
    /// The `len` slots of a copy that shares `shared` everywhere but in `listed` (ascending).
    Sparse { len: usize, shared: Value, listed: Vec<(usize, EnvironmentSlot)> },
}

impl EnvironmentRuns {
    /// A run whose slots own `values`, in order (`EnvironmentRuns::copy_from_values`).
    pub(crate) fn copy_from_values(&mut self, values: impl ExactSizeIterator<Item = Value>) -> EnvironmentRun {
        let run = self.alloc(values.len() as u32);
        for (slot, value) in self.body_mut(run).iter_mut().zip(values) {
            *slot = value.to_bits();
        }
        run
    }

    /// A run of `len` slots: the `captured` ones (the bits of `captured`) own the values at `values`,
    /// the rest are uninitialized (`DELETED`), as `EnvironmentRuns::copy_from_captured`.
    ///
    /// # Safety
    /// `values` holds a readable value at every index `captured` names, each below `len`, and none
    /// of them shares a slot (`Value::shared_environment_owner`).
    pub(crate) unsafe fn copy_from_captured(
        &mut self,
        len: usize,
        captured: u64,
        values: *const Value,
    ) -> EnvironmentRun {
        let run = self.alloc(len as u32);
        let body = self.body_mut(run);
        body.fill(Value::DELETED.to_bits());
        let mut remaining = captured;
        while remaining != 0 {
            let slot = remaining.trailing_zeros() as usize;
            debug_assert!(slot < len);
            // SAFETY: as the caller guarantees.
            body[slot] = unsafe { *values.add(slot) }.to_bits();
            remaining &= remaining - 1;
        }
        run
    }

    /// Writes a planned copy to a new run.
    pub(crate) fn commit(&mut self, copy: SlotCopy) -> EnvironmentRun {
        match copy {
            SlotCopy::Dense(slots) => self.dense_copy(&slots),
            SlotCopy::Sparse { len, shared, listed } => self.sparse_copy(len, shared, &listed),
        }
    }

    /// A dense run whose slots are `slots`.
    fn dense_copy(&mut self, slots: &[EnvironmentSlot]) -> EnvironmentRun {
        let run = self.alloc(slots.len() as u32);
        for (word, slot) in self.body_mut(run).iter_mut().zip(slots) {
            *word = slot.0.to_bits();
        }
        run
    }

    /// The sparse run of a `len`-slot copy that shares `shared` everywhere but in `listed`.
    fn sparse_copy(&mut self, len: usize, shared: Value, listed: &[(usize, EnvironmentSlot)]) -> EnvironmentRun {
        let words = SPARSE_ENTRIES_START + listed.len() * SPARSE_ENTRY_WORDS;
        let run = self.alloc(words as u32);
        *self.header_mut(run) = super::EnvironmentRunHeader::sparse(words as u32);
        let body = as_slots_mut(self.body_mut(run));
        body[0] = EnvironmentSlot(Value::environment_index(
            u32::try_from(len).expect("an environment's slots fit u32"),
        ));
        body[1] = EnvironmentSlot(shared);
        for (entry, (index, slot)) in listed.iter().enumerate() {
            let at = SPARSE_ENTRIES_START + entry * SPARSE_ENTRY_WORDS;
            body[at] = EnvironmentSlot(Value::environment_index(
                u32::try_from(*index).expect("an environment's slots fit u32"),
            ));
            body[at + 1] = *slot;
        }
        run
    }

    /// The plan of a copy of `slots`: dense, or sparse around the owner most of them share
    /// (`compacted`), when that takes fewer words.
    fn plan_copy(slots: Vec<EnvironmentSlot>) -> SlotCopy {
        let len = slots.len();
        if len < SPARSE_CLONE_MIN_SLOTS {
            return SlotCopy::Dense(slots);
        }
        let Some((owner, sharing)) = majority_owner(&slots) else {
            return SlotCopy::Dense(slots);
        };
        let listed = len - sharing;
        if SPARSE_ENTRIES_START + listed * SPARSE_ENTRY_WORDS >= len {
            return SlotCopy::Dense(slots);
        }
        let shared = Value::shared_environment_slot(owner);
        let unshared = slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.0 != shared)
            .map(|(index, slot)| (index, *slot))
            .collect();
        SlotCopy::Sparse { len, shared, listed: unshared }
    }

    /// The plan of the per-iteration copy of the environment `run` holds, which `environment` names
    /// (`EnvironmentRuns::iteration_copy_plan`): a `reset` slot is `undefined`, a `fresh` slot owns its
    /// current value (`owned_value` reads a shared slot from its owner), and every other slot shares
    /// with the slot's current owner. The copy's default owner is the one most slots share, so a copy
    /// of a copy stays sparse. `fresh` and `reset` are sorted.
    pub(crate) fn iteration_copy_plan(
        &self,
        run: EnvironmentRun,
        environment: Value,
        fresh: &[u16],
        reset: Resets<'_>,
        owned_value: impl Fn(Value, usize) -> Option<Value>,
    ) -> Option<SlotCopy> {
        let Some((len, owner)) = self.sparse(run) else {
            return self.dense_iteration_plan(run, environment, fresh, reset, &owned_value);
        };
        let copy_slot = |index: usize| self.copy_slot(run, environment, index, fresh, reset, &owned_value);
        let shared = Value::shared_environment_slot(owner);
        let listed = self.listed_copy_slots(run, len, shared, fresh, reset, &copy_slot)?;
        if SPARSE_ENTRIES_START + listed.len() * SPARSE_ENTRY_WORDS >= len {
            let copy = (0..len).map(copy_slot).collect::<Option<Vec<_>>>()?;
            return Some(SlotCopy::Dense(copy));
        }
        Some(SlotCopy::Sparse { len, shared, listed })
    }

    /// What slot `index` of the copy of `run` owns: a reset slot is `undefined`, a fresh one its
    /// value, and any other shares with its current owner.
    fn copy_slot(
        &self,
        run: EnvironmentRun,
        environment: Value,
        index: usize,
        fresh: &[u16],
        reset: Resets<'_>,
        owned_value: &impl Fn(Value, usize) -> Option<Value>,
    ) -> Option<EnvironmentSlot> {
        let slot = u16::try_from(index).ok()?;
        if reset.contains(slot) {
            return Some(EnvironmentSlot::owned(Value::UNDEFINED));
        }
        let fresh = fresh.binary_search(&slot).is_ok();
        Some(match self.state(run, index)? {
            EnvironmentSlotState::Owned(value) if fresh => EnvironmentSlot::owned(value),
            EnvironmentSlotState::Owned(_) => EnvironmentSlot::shared(environment),
            EnvironmentSlotState::Shared(owner) if fresh => {
                EnvironmentSlot::owned(owned_value(owner, index)?)
            }
            EnvironmentSlotState::Shared(owner) => EnvironmentSlot::shared(owner),
        })
    }

    /// The plan of the iteration copy of a dense run: every slot shares with its current owner, then
    /// the fresh and reset ones own.
    fn dense_iteration_plan(
        &self,
        run: EnvironmentRun,
        environment: Value,
        fresh: &[u16],
        reset: Resets<'_>,
        owned_value: &impl Fn(Value, usize) -> Option<Value>,
    ) -> Option<SlotCopy> {
        let copy = (0..self.len(run))
            .map(|index| self.copy_slot(run, environment, index, fresh, reset, owned_value))
            .collect::<Option<Vec<_>>>()?;
        Some(Self::plan_copy(copy))
    }

    /// The slots a sparse copy lists: each index below `len` that is fresh, reset, or listed by this
    /// sparse source, with the slot `copy_slot` gives it, unless that slot is `shared`.
    fn listed_copy_slots(
        &self,
        run: EnvironmentRun,
        len: usize,
        shared: Value,
        fresh: &[u16],
        reset: Resets<'_>,
        copy_slot: &impl Fn(usize) -> Option<EnvironmentSlot>,
    ) -> Option<Vec<(usize, EnvironmentSlot)>> {
        // Each list is ascending (sparse entries by position, `fresh` and `reset` sorted), so their
        // union is merged, never sorted.
        let mut indexes = merge_ascending(
            merge_ascending(
                self.sparse_indexes(run),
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

/// The owner most of `slots` share, with how many slots it shares; `None` when none is shared.
fn majority_owner(slots: &[EnvironmentSlot]) -> Option<(Value, usize)> {
    let mut owners: Vec<(Value, usize)> = Vec::new();
    for slot in slots {
        if let EnvironmentSlotState::Shared(owner) = slot.state() {
            match owners.iter_mut().find(|(candidate, _)| *candidate == owner) {
                Some((_, count)) => *count += 1,
                None => owners.push((owner, 1)),
            }
        }
    }
    owners.into_iter().max_by_key(|(_, count)| *count)
}

#[test]
fn sparse_listing_words_are_never_indexable_slots() {
    use crate::staged::{Arenas, Concrete, environment};

    let mut runs = EnvironmentRuns::default();
    let owner = Value::heap(1);
    let listed = EnvironmentSlot(Value::number(42.0));
    let run = runs.sparse_copy(64, Value::shared_environment_slot(owner), &[(9, listed)]);
    let header = runs.header_address(run);
    let words = SPARSE_ENTRIES_START + SPARSE_ENTRY_WORDS;
    assert_eq!(runs.sparse(run).map(|(n, v)| (n, v.to_bits())), Some((64, owner.to_bits())));
    // SAFETY: the run remains live and unmoved throughout these reads.
    assert_eq!(unsafe { EnvironmentRuns::storage_len(header) }, words);
    let mut stage = Concrete::over(Arenas::default());
    for slot in 0..words as u16 {
        let address = header as u64;
        assert_eq!(environment::environment_slot(&mut stage, address, slot, ()), None);
        let value = Value::UNDEFINED.to_bits();
        assert_eq!(environment::environment_slot_store(&mut stage, address, slot, value, ()), None);
        assert_eq!(environment::environment_slot_define(&mut stage, address, slot, value, ()), None);
    }
    assert_eq!(runs.sparse(run).map(|(n, v)| (n, v.to_bits())), Some((64, owner.to_bits())));
    runs.release(run);
}
