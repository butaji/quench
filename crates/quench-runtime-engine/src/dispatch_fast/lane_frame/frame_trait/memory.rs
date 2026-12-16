//! The lane frame's scoped name, capture, environment and Wasm memory steps of the `Frame` trait, as inherent helpers.

use quench_runtime::staged::Arenas;
use super::*;

/// The completion of a `Return` record in each leaf form, by the form's index.
const RETURN_IN_LANE: [fn(*mut LaneContext, Registers, Value) -> Option<Resumed>;
    crate::dispatch_fast::protocol_misses::returns::LEAF_FORMS as usize] = [
    return_record_in_lane::<0>,
    return_record_in_lane::<1>,
    return_record_in_lane::<2>,
    return_record_in_lane::<3>,
    return_record_in_lane::<4>,
];

impl<const ACC: u8> LaneFrame<ACC> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_scoped_name(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        receiver: Option<Register>,
        atom: Atom,
    ) -> Option<()> {
        let ScopeReads {
            context, ip, site, ..
        } = self.scope?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe {
            super::super::scoped_names::scoped_name_into(
                context,
                self.registers,
                ip,
                atom,
                destination,
                receiver,
                site,
            )
        }
        .then_some(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_scoped_store(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        atom: Atom,
        value: u64,
    ) -> Option<()> {
        let ScopeReads { context, ip, .. } = self.scope?;
        // SAFETY: as `scoped_name`.
        unsafe {
            super::super::scoped_names::scoped_store_into(context, self.registers, ip, atom, value)
        }
        .then_some(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_scoped_local_store(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
    ) -> Option<()> {
        let ScopeReads { context, ip, .. } = self.scope?;
        // SAFETY: as `scoped_name`.
        unsafe {
            super::super::scoped_names::scoped_local_store_into(
                context,
                self.registers,
                ip,
                slot,
                value,
            )
        }
        .then_some(())
    }

    /// Inlined, as `Reads::word`: a call would take the frame's address and keep the whole frame in memory,
    /// initialized in full before the capture row's read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_capture_slot(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Boxing)> {
        // The own scope's slot first, each test its own branch: the read is the hot capture.
        if depth == 0 && !root
            && let Some(slots) = self.capture_slots
            // SAFETY: the running function's dense storage, found this run
            // (`LaneContext::capture`); the scoped read retains the bounds and marker checks.
            && let Some(value) = unsafe { quench_runtime::tier_surface::EnvironmentRuns::read_storage(slots, slot) }
        {
            return Some((value.to_bits(), Boxing::Value));
        }
        Some((
            self.reads.capture(depth, slot, root)?.to_bits(),
            Boxing::Value,
        ))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_environment(&mut self, _stage: &mut Concrete<Arenas>, slot: u16) -> Option<(u64, Boxing)> {
        let EnvironmentReads { context, window } = self.environment?;
        // SAFETY: the running lane's context, live for the row's step.
        let (storage, _) = unsafe { environment_of(context, slot, false, window) }?;
        Some((storage as u64, Boxing::Value))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_environment_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        // A window whose names resolve through its scope leaves its local stores to the scope's rules (`scoped_local_store`).
        if self.scope.is_some() {
            return None;
        }
        let EnvironmentReads { context, window } = self.environment?;
        // SAFETY: as `environment`; `write` took the environment's barrier, and no collection runs in the lane.
        let storage = unsafe { environment_write_storage(context, slot, window) }?;
        // An initializing store defines over the binding's dead zone; any other stores to a live binding.
        let value = Value::from_bits(value);
        let mut stage = unsafe { environment_stage(context) };
        let storage = storage as u64;
        let stored = if initialize {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_define(
                    &mut stage, storage, slot, value,
                )
            }
        } else {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_store(
                    &mut stage, storage, slot, value,
                )
            }
        };
        stored.then_some(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_return_raw(
        &mut self,
        stage: &mut Concrete<Arenas>,
        register: Register,
    ) -> Option<LaneControl> {
        let cx = self.wasm_return?;
        let value = Value::from_bits64(self.raw_read(stage, register)?)?;
        // SAFETY: the running lane's context, which `row_frame` took the completion from.
        let resumed = super::super::lane_complete_wasm_activation(cx, value)?;
        Some(LaneControl::Resumed(resumed))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn frame_ret(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
    ) -> Option<LaneControl> {
        let (cx, leaf) = self.returns?;
        let value = self.read_value(register);
        // A leaf past the table's last form completes as the last form.
        let form = usize::from(leaf).min(RETURN_IN_LANE.len() - 1);
        let resumed = RETURN_IN_LANE[form](cx, self.registers, value)?;
        Some(LaneControl::Resumed(resumed))
    }

}
