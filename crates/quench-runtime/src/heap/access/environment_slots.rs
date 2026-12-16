//! Heap access: environment slots.

use super::*;
use crate::heap::{EnvironmentRead, EnvironmentRun, EnvironmentRuns};


impl Heap {
    pub(crate) fn environment_binding_owner(&self, environment: Value) -> Option<Value> {
        match self.environment_scope(environment)?.dynamic_bindings() {
            EnvironmentBindings::Owned(_) => Some(environment),
            EnvironmentBindings::Shared(owner) => Some(*owner),
        }
    }

    pub(crate) fn environment_bindings(&self, environment: Value) -> Option<&Vec<(Atom, Value)>> {
        let owner = self.environment_binding_owner(environment)?;
        match self.environment_scope(owner)?.dynamic_bindings() {
            EnvironmentBindings::Owned(bindings) => Some(bindings),
            EnvironmentBindings::Shared(_) => None,
        }
    }

    pub(crate) fn environment_bindings_mut(
        &mut self,
        environment: Value,
    ) -> Option<&mut Vec<(Atom, Value)>> {
        let owner = self.environment_binding_owner(environment)?;
        // The bindings are traced with their environment: it passes its barrier, as a slot store's does.
        self.remember_cell(owner);
        match &mut self.environment_scope_mut(owner)?.dynamic_bindings {
            EnvironmentBindings::Owned(bindings) => Some(bindings),
            EnvironmentBindings::Shared(_) => None,
        }
    }

    pub(crate) fn environment_slot_owner(&self, environment: Value, slot: usize) -> Option<Value> {
        let run = self.environment(environment)?.slots;
        match self.environment_runs.state(run, slot)? {
            EnvironmentSlotState::Owned(_) => Some(environment),
            EnvironmentSlotState::Shared(owner) => Some(owner),
        }
    }

    pub fn environment_slot(&self, environment: Value, slot: usize) -> Option<Value> {
        let run = self.environment(environment)?.slots;
        match self.environment_runs.state(run, slot)? {
            EnvironmentSlotState::Owned(value) => Some(value),
            // A shared slot names its owner, which holds the slot itself.
            EnvironmentSlotState::Shared(owner) => self.owned_environment_slot(owner, slot),
        }
    }

    /// The value `slot` of `environment` owns, where it owns one (`EnvironmentRuns::owned`).
    fn owned_environment_slot(&self, environment: Value, slot: usize) -> Option<Value> {
        let run = self.environment(environment)?.slots;
        self.environment_runs.owned(run, slot)
    }

    /// The ordinary value of `slot` of `environment`, through the owner a shared slot names
    /// (`EnvironmentRuns::iteration_copy_plan`): `None` past the slots or at a binding in its dead zone.
    #[inline]
    pub fn environment_slot_ordinary(&self, environment: Value, slot: usize) -> Option<Value> {
        self.environment_slot(environment, slot)
            .filter(|value| !value.is_internal_marker())
    }

    /// Stores `value` to the initialized `slot` of `environment`, in the owner a shared slot names, past
    /// the owner's write barrier: whether it stored (`false` past the slots or at a binding in its dead zone).
    pub fn store_environment_slot_ordinary(
        &mut self,
        environment: Value,
        slot: usize,
        value: Value,
    ) -> bool {
        self.write_environment_slot(environment, slot, value, |current| {
            !current.is_internal_marker()
        })
    }

    /// Defines `slot` of `environment` as `value`, as `store_environment_slot_ordinary` stores, over the
    /// binding's dead zone too (`staged::environment::environment_slot_define`): a declaration's first
    /// value, or the hole `InitializeTdz` opens.
    pub fn define_environment_slot_ordinary(
        &mut self,
        environment: Value,
        slot: usize,
        value: Value,
    ) -> bool {
        self.write_environment_slot(environment, slot, value, |current| {
            !current.is_internal_marker() || current.is_deleted()
        })
    }

    /// The write of `value` to `slot` of `environment`'s owner where its current value is `admitted`, past
    /// the owner's barrier: whether it wrote.
    fn write_environment_slot(
        &mut self,
        environment: Value,
        slot: usize,
        value: Value,
        admitted: impl FnOnce(Value) -> bool,
    ) -> bool {
        let Some(owner) = self.environment_slot_owner(environment, slot) else {
            return false;
        };
        if !self
            .owned_environment_slot(owner, slot)
            .is_some_and(admitted)
        {
            return false;
        }
        self.remember_cell(owner);
        match self.environment_slot_mut_of(owner, slot) {
            Some(binding) => {
                *binding = value;
                true
            }
            None => false,
        }
    }

    /// Slot `slot` of `environment`, in the owner a shared slot names, for a store: the owner passes its write
    /// barrier first, so the store may leave a young value in an old environment (the only writable slot this
    /// hands out is past the barrier; an unbarriered one let a minor collection free a value a slot still held).
    pub fn environment_slot_mut(&mut self, environment: Value, slot: usize) -> Option<&mut Value> {
        let owner = self.environment_slot_owner(environment, slot)?;
        self.remember_cell(owner);
        self.environment_slot_mut_of(owner, slot)
    }

    /// The owned slot `slot` of the environment `environment`, writable (`EnvironmentRuns::owned_mut`).
    fn environment_slot_mut_of(&mut self, environment: Value, slot: usize) -> Option<&mut Value> {
        let run = self.environment(environment)?.slots;
        self.environment_runs.owned_mut(run, slot)
    }

    /// The plan of a per-iteration copy of `environment`: the `fresh` slots own the current values,
    /// the `reset` ones own `undefined`, and the rest share the slot's owner. Committed by
    /// `environment_runs.commit`.
    pub(crate) fn clone_environment_slots(
        &self,
        environment: Value,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
    ) -> Option<crate::heap::environment_arena::SlotCopy> {
        let run = self.environment(environment)?.slots;
        self.environment_runs.iteration_copy_plan(
            run,
            environment,
            fresh,
            reset,
            |owner, index| self.owned_environment_slot(owner, index),
        )
    }

    /// `await_state`, mutably, past the write barrier.
    /// The environment `value` names, while it lives.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn environment(&self, value: Value) -> Option<&EnvironmentRecord> {
        let record_id = value.direct_environment_index()?;
        // SAFETY: an occupied id names an initialized record.
        self.environment_records
            .is_live(record_id)
            .then(|| unsafe { self.environment_records.get_live(record_id) })
    }

    /// `environment` of a value reached from a live root, a register or another live record's
    /// link, which the collector keeps live: no occupancy test (checked in debug builds). The
    /// lane's hot capture reads take this; a value of unknown provenance takes `environment`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn reachable_environment(&self, value: Value) -> Option<&EnvironmentRecord> {
        let record_id = value.direct_environment_index()?;
        debug_assert!(
            self.environment_records.is_live(record_id),
            "a reachable environment is live"
        );
        // SAFETY: a reachable record is live, so occupied and initialized.
        Some(unsafe { self.environment_records.get_live(record_id) })
    }

    /// `environment`, mutably, past the write barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    /// The header address of the storage the environment `value` names (`EnvironmentRuns::header_address`):
    /// the address a native read or the engine's window reads it at, stable for the run's life.
    pub fn environment_storage(&self, value: Value) -> Option<*const usize> {
        let run = self.environment(value)?.slots;
        Some(self.environment_runs.header_address(run))
    }

    /// Links the run of `child` to the run of `parent` in the current collection, for a capture walk to
    /// hop from one to the other (`EnvironmentRuns::link`). Both must be live environments.
    pub fn link_environment_runs(&mut self, child: Value, parent: Value) {
        let (Some(child_run), Some(parent_run), Some(parent_record)) = (
            self.environment(child).map(|record| record.slots),
            self.environment(parent).map(|record| record.slots),
            parent.direct_environment_index(),
        ) else {
            return;
        };
        let epoch = self.collection_epoch();
        // SAFETY: both runs belong to live environments of this heap, and no slice of the arena is borrowed.
        unsafe {
            EnvironmentRuns::link(
                self.environment_runs.base(),
                child_run,
                parent_record,
                parent_run,
                epoch,
            )
        };
    }

    /// The number of slots the environment `value` names holds (`EnvironmentRuns::len`).
    pub fn environment_slot_count(&self, value: Value) -> Option<usize> {
        let run = self.environment(value)?.slots;
        Some(self.environment_runs.len(run))
    }

    /// The header address of run `run` where it is dense: a sparse run has no dense storage to read
    /// (`EnvironmentRuns::read_storage` misses at it).
    pub fn dense_environment_storage(&self, run: EnvironmentRun) -> Option<*const usize> {
        self.environment_runs
            .is_dense(run)
            .then(|| self.environment_runs.header_address(run))
    }

    pub fn environment_mut(&mut self, value: Value) -> Option<&mut EnvironmentRecord> {
        let record_id = value.direct_environment_index()?;
        if !self.environment_records.is_live(record_id) {
            return None;
        }
        // SAFETY: occupied, so initialized; `&mut self` is exclusive.
        Some(unsafe { self.environment_records.get_live_mut(record_id) })
    }
}
