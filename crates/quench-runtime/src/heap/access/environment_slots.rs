//! Heap access: environment slots.

use super::*;

impl Heap {
    pub(crate) fn environment_binding_owner(&self, environment: Value) -> Option<Value> {
        match self.environment(environment)?.scope.dynamic_bindings() {
            EnvironmentBindings::Owned(_) => Some(environment),
            EnvironmentBindings::Shared(owner) => Some(*owner),
        }
    }

    pub(crate) fn environment_bindings(&self, environment: Value) -> Option<&Vec<(Atom, Value)>> {
        let owner = self.environment_binding_owner(environment)?;
        match self.environment(owner)?.scope.dynamic_bindings() {
            EnvironmentBindings::Owned(bindings) => Some(bindings),
            EnvironmentBindings::Shared(_) => None,
        }
    }

    pub(crate) fn environment_bindings_mut(
        &mut self,
        environment: Value,
    ) -> Option<&mut Vec<(Atom, Value)>> {
        let owner = self.environment_binding_owner(environment)?;
        match &mut self
            .environment_mut(owner)?
            .scope
            .make_mut()
            .dynamic_bindings
        {
            EnvironmentBindings::Owned(bindings) => Some(bindings),
            EnvironmentBindings::Shared(_) => None,
        }
    }

    pub(crate) fn environment_slot_owner(&self, environment: Value, slot: usize) -> Option<Value> {
        match self.environment(environment)?.slots.state(slot)? {
            EnvironmentSlotState::Owned(_) => Some(environment),
            EnvironmentSlotState::Shared(owner) => Some(owner),
        }
    }

    pub fn environment_slot(&self, environment: Value, slot: usize) -> Option<Value> {
        match self.environment(environment)?.slots.state(slot)? {
            EnvironmentSlotState::Owned(value) => Some(value),
            // A shared slot names its owner, which holds the slot itself.
            EnvironmentSlotState::Shared(owner) => self.environment(owner)?.slots.owned(slot),
        }
    }

    /// The ordinary value of `slot` of `environment`, through the owner a shared slot names
    /// (`EnvironmentSlots::iteration_copy`): `None` past the slots or at a binding in its dead zone.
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
            .environment(owner)
            .and_then(|owned| owned.slots.owned(slot))
            .is_some_and(admitted)
        {
            return false;
        }
        self.remember_cell(owner);
        match self
            .environment_mut(owner)
            .and_then(|owned| owned.slots.owned_mut(slot))
        {
            Some(binding) => {
                *binding = value;
                true
            }
            None => false,
        }
    }

    pub fn environment_slot_mut(&mut self, environment: Value, slot: usize) -> Option<&mut Value> {
        let owner = self.environment_slot_owner(environment, slot)?;
        self.environment_mut(owner)?.slots.owned_mut(slot)
    }

    /// A per-iteration copy of `environment`: the `fresh` slots own the current values,
    /// the `reset` ones own `undefined`, and the rest share the slot's owner.
    pub(crate) fn clone_environment_slots(
        &self,
        environment: Value,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
    ) -> Option<EnvironmentSlots> {
        self.environment(environment)?.slots.iteration_copy(
            environment,
            fresh,
            reset,
            |owner, index| self.environment(owner)?.slots.owned(index),
        )
    }

    /// `await_state`, mutably, past the write barrier.
    /// The environment `value` names, while it lives.
    #[inline(always)]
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
    #[inline(always)]
    pub fn reachable_environment(&self, value: Value) -> Option<&EnvironmentRecord> {
        let record_id = value.direct_environment_index()?;
        debug_assert!(
            self.environment_records.is_live(record_id),
            "a reachable environment is live"
        );
        // SAFETY: a reachable record is live, so occupied and initialized.
        Some(unsafe { self.environment_records.get_live(record_id) })
    }

    /// `reachable_environment`, mutably, past the write barrier.
    #[inline(always)]
    pub(crate) fn reachable_environment_mut(
        &mut self,
        value: Value,
    ) -> Option<&mut EnvironmentRecord> {
        let record_id = value.direct_environment_index()?;
        debug_assert!(
            self.environment_records.is_live(record_id),
            "a reachable environment is live"
        );
        // SAFETY: as `reachable_environment`; `&mut self` is exclusive.
        Some(unsafe {
            self.environment_records
                .get_live_mut(record_id, &self.properties)
        })
    }

    /// `environment`, mutably, past the write barrier.
    #[inline(always)]
    pub fn environment_mut(&mut self, value: Value) -> Option<&mut EnvironmentRecord> {
        let record_id = value.direct_environment_index()?;
        if !self.environment_records.is_live(record_id) {
            return None;
        }
        // SAFETY: occupied, so initialized; `&mut self` is exclusive.
        Some(unsafe {
            self.environment_records
                .get_live_mut(record_id, &self.properties)
        })
    }
}
