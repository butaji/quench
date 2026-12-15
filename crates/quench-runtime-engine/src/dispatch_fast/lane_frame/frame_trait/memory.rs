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

impl<const ACC: u8, const MODE: u8> LaneFrame<ACC, MODE> {
    #[inline(always)]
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

    #[inline(always)]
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

    #[inline(always)]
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
    #[inline(always)]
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

    #[inline(always)]
    pub(super) fn frame_environment(&mut self, _stage: &mut Concrete<Arenas>) -> Option<(u64, Boxing)> {
        let EnvironmentReads { context, window } = self.environment?;
        // SAFETY: the running lane's context, live for the row's step.
        let storage = unsafe { environment_read(context, window) }?;
        Some((storage as u64, Boxing::Value))
    }

    #[inline(always)]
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

    #[inline(always)]
    pub(super) fn frame_wasm_read(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        rep: WasmRep,
    ) -> Option<u64> {
        let value = self.registers.get(register);
        Some(match rep {
            WasmRep::Int32 => u64::from(value.as_int()? as u32),
            WasmRep::Bits64 => value.bits64()?,
            WasmRep::RawBits64 | WasmRep::Tagged => value.to_bits(),
        })
    }

    #[inline(always)]
    pub(super) fn frame_wasm_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        word: u64,
        rep: WasmRep,
    ) -> Option<u64> {
        let value = match rep {
            WasmRep::Int32 => self.view.integers.encode(word as u32 as i32),
            WasmRep::Bits64 => Value::from_bits64(word)?,
            WasmRep::RawBits64 | WasmRep::Tagged => Value::from_bits(word),
        };
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    #[inline(always)]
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

    #[inline(always)]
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

    #[inline(always)]
    pub(super) fn frame_wasm_global_load(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        binding: u64,
    ) -> Option<u64> {
        let globals = self.globals?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_global_load(
                globals.context,
                Value::from_bits(binding),
            )?
        };
        Some(value.to_bits())
    }

    #[inline(always)]
    pub(super) fn frame_wasm_global_store(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        binding: u64,
        value: u64,
    ) -> Option<()> {
        let globals = self.globals?;
        // SAFETY: as for `wasm_global_load`.
        let stored = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_global_store(
                globals.context,
                Value::from_bits(binding),
                Value::from_bits(value),
            )
        };
        stored.then_some(())
    }

    #[inline(always)]
    pub(super) fn frame_wasm_instance_slot(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u32,
    ) -> Option<u64> {
        let globals = self.globals?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_instance_slot(globals.context, slot)
        }?;
        Some(value.to_bits())
    }

    #[inline(always)]
    pub(super) fn frame_vector_constant(
        &mut self,
        stage: &mut Concrete<Arenas>,
        constant: Constant,
    ) -> Option<[u8; 16]> {
        let vectors = self.vectors?;
        let (word, _) = <Self as Frame<Concrete<Arenas>>>::constant(self, stage, constant);
        // SAFETY: as for `vector`.
        unsafe {
            crate::dispatch_fast::wasm_instance::wasm_vector_read(
                vectors.context,
                Value::from_bits(word),
            )
        }
    }

    #[inline(always)]
    pub(super) fn frame_set_vector(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        bytes: [u8; 16],
    ) -> Option<u64> {
        let vectors = self.vectors?;
        // SAFETY: as for `vector`.
        let value = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_vector_alloc(vectors.context, bytes)
        }?;
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    #[inline(always)]
    pub(super) fn frame_direct_memory(&mut self) -> Option<&mut [u8]> {
        let (bytes, length) = self.memory?;
        if length == 0 {
            return Some(Default::default());
        }
        // SAFETY: `bytes` is the memory the view resolved in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some(unsafe { std::slice::from_raw_parts_mut(bytes, length) })
    }

    #[inline(always)]
    pub(super) fn frame_wasm_memory(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        let WasmMemories { context } = self.memories?;
        // SAFETY: the context is the running lane's, live for the row's step.
        let (bytes, length, wide) = unsafe {
            super::super::host_reads::wasm_memory_of(context, self.registers.get(register))
        }?;
        if length == 0 {
            return Some((Default::default(), wide));
        }
        // SAFETY: `bytes` is the memory the value names in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some((
            unsafe { std::slice::from_raw_parts_mut(bytes, length) },
            wide,
        ))
    }

    #[inline(always)]
    pub(super) fn frame_wasm_memory_page_bits(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
    ) -> Option<u32> {
        let WasmMemories { context } = self.memories?;
        // SAFETY: the context is the running lane's, live for the row's step.
        unsafe {
            super::super::host_reads::wasm_memory_page_bits_of(
                context,
                self.registers.get(register),
            )
        }
    }
}
