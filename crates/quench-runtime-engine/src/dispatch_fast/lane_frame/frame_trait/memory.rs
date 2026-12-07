//! The lane frame's scoped name, capture, environment and Wasm memory steps of the `Frame` trait, as inherent helpers.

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
    #[inline]
    pub(super) fn frame_scoped_name(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        receiver: Option<Register>,
        atom: u32,
    ) -> Option<()> {
        let ScopeReads {
            context,
            ip,
            name,
            site,
            ..
        } = self.capabilities().scope()?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe {
            name(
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

    #[inline]
    pub(super) fn frame_scoped_store(
        &mut self,
        _stage: &mut Concrete,
        atom: u32,
        value: u64,
    ) -> Option<()> {
        let ScopeReads {
            context, ip, store, ..
        } = self.capabilities().scope()?;
        // SAFETY: as `scoped_name`.
        unsafe { store(context, self.registers, ip, atom, value) }.then_some(())
    }

    #[inline]
    pub(super) fn frame_scoped_local_store(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
    ) -> Option<()> {
        let ScopeReads {
            context, ip, local, ..
        } = self.capabilities().scope()?;
        // SAFETY: as `scoped_name`.
        unsafe { local(context, self.registers, ip, slot, value) }.then_some(())
    }

    #[inline]
    pub(super) fn frame_capture_slot(
        &mut self,
        _stage: &mut Concrete,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Boxing)> {
        // The own scope's slot first, each test its own branch: the read is the hot capture.
        if depth == 0 && !root
            && let Some(slots) = self.capabilities().capture_slots()
            // SAFETY: the running function's dense storage, found this run
            // (`LaneContext::capture`); the scoped read retains the bounds and marker checks.
            && let Some(value) = unsafe { quench_runtime::tier_surface::EnvironmentSlots::read_storage(slots, slot) }
        {
            return Some((value.to_bits(), Boxing::Value));
        }
        Some((
            self.reads.capture(depth, slot, root)?.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline]
    pub(super) fn frame_environment(&mut self, _stage: &mut Concrete) -> Option<(u64, Boxing)> {
        let EnvironmentReads { context, read, .. } = self.capabilities().environment()?;
        // SAFETY: the running lane's context, live for the row's step.
        let storage = unsafe { read(context) }?;
        Some((storage as u64, Boxing::Value))
    }

    #[inline]
    pub(super) fn frame_environment_write(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        // A window whose names resolve through its scope leaves its local stores to the scope's rules (`scoped_local_store`).
        let capabilities = self.capabilities();
        if capabilities.scope().is_some() {
            return None;
        }
        let EnvironmentReads { context, write, .. } = capabilities.environment()?;
        // SAFETY: as `environment`; `write` took the environment's barrier, and no collection runs in the lane.
        let storage = unsafe { write(context, slot) }?;
        // An initializing store defines over the binding's dead zone; any other stores to a live binding.
        let value = Value::from_bits(value);
        let stored = if initialize {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_define(
                    storage, slot, value,
                )
            }
        } else {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_store(
                    storage, slot, value,
                )
            }
        };
        stored.then_some(())
    }

    #[inline]
    pub(super) fn frame_wasm_read(
        &mut self,
        _stage: &mut Concrete,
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

    #[inline]
    pub(super) fn frame_wasm_write(
        &mut self,
        _stage: &mut Concrete,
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

    #[inline]
    pub(super) fn frame_return_raw(
        &mut self,
        stage: &mut Concrete,
        register: Register,
    ) -> Option<LaneControl> {
        let (context, complete) = self.capabilities().wasm_return()?;
        let value = Value::from_bits64(self.raw_read(stage, register)?)?;
        // SAFETY: the running lane's context, which `row_frame` took the completion from.
        let resumed = unsafe { complete(context, value) }?;
        Some(LaneControl::Resumed(resumed))
    }

    #[inline]
    pub(super) fn frame_ret(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
    ) -> Option<LaneControl> {
        let (cx, leaf) = self.returns?;
        let value = self.read_value(register);
        // A leaf past the table's last form completes as the last form.
        let form = usize::from(leaf).min(RETURN_IN_LANE.len() - 1);
        let resumed = RETURN_IN_LANE[form](cx, self.registers, value)?;
        Some(LaneControl::Resumed(resumed))
    }

    #[inline]
    pub(super) fn frame_wasm_global_load(
        &mut self,
        _stage: &mut Concrete,
        binding: u64,
    ) -> Option<u64> {
        let globals = self.capabilities().globals()?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe { (globals.load)(globals.context, Value::from_bits(binding))? };
        Some(value.to_bits())
    }

    #[inline]
    pub(super) fn frame_wasm_global_store(
        &mut self,
        _stage: &mut Concrete,
        binding: u64,
        value: u64,
    ) -> Option<()> {
        let globals = self.capabilities().globals()?;
        // SAFETY: as for `wasm_global_load`.
        let stored = unsafe {
            (globals.store)(
                globals.context,
                Value::from_bits(binding),
                Value::from_bits(value),
            )
        };
        stored.then_some(())
    }

    #[inline]
    pub(super) fn frame_wasm_instance_slot(
        &mut self,
        _stage: &mut Concrete,
        slot: u32,
    ) -> Option<u64> {
        let globals = self.capabilities().globals()?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe { (globals.instance_slot)(globals.context, slot) }?;
        Some(value.to_bits())
    }

    #[inline]
    pub(super) fn frame_vector_constant(
        &mut self,
        stage: &mut Concrete,
        constant: Constant,
    ) -> Option<[u8; 16]> {
        let vectors = self.capabilities().vectors()?;
        let (word, _) = <Self as Frame<Concrete>>::constant(self, stage, constant);
        // SAFETY: as for `vector`.
        unsafe { (vectors.read)(vectors.context, Value::from_bits(word)) }
    }

    #[inline]
    pub(super) fn frame_set_vector(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        bytes: [u8; 16],
    ) -> Option<u64> {
        let vectors = self.capabilities().vectors()?;
        // SAFETY: as for `vector`.
        let value = unsafe { (vectors.alloc)(vectors.context, bytes) }?;
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    #[inline]
    pub(super) fn frame_direct_memory(&mut self) -> Option<&mut [u8]> {
        let (bytes, length) = self.memory?;
        if length == 0 {
            return Some(Default::default());
        }
        // SAFETY: `bytes` is the memory the view resolved in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some(unsafe { std::slice::from_raw_parts_mut(bytes, length) })
    }

    #[inline]
    pub(super) fn frame_wasm_memory(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        let WasmMemories {
            context, resolve, ..
        } = self.capabilities().memories()?;
        // SAFETY: the context is the running lane's, live for the row's step.
        let (bytes, length, wide) = unsafe { resolve(context, self.registers.get(register)) }?;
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

    #[inline]
    pub(super) fn frame_wasm_memory_page_bits(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
    ) -> Option<u32> {
        let WasmMemories {
            context, page_bits, ..
        } = self.capabilities().memories()?;
        // SAFETY: the context is the running lane's, live for the row's step.
        unsafe { page_bits(context, self.registers.get(register)) }
    }
}
