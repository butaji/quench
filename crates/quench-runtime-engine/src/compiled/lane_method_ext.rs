//! The lane method's compiled-tier extensions: publishing compiled code, the lane method and exit methods, and the lane's VM entry.

use super::*;

/// Publishes compiled `code` of a region lowered with `body_signature_in_lane` to executable
/// memory, and its entry.
pub(super) fn publish_body(code: &[u8]) -> Option<(CodeMemory, BodyEntry)> {
    let memory = publish_code(code)?;
    // SAFETY: callers lower the region with `body_signature_in_lane`.
    let entry = unsafe { std::mem::transmute::<*mut u8, BodyEntry>(memory.pointer()) };
    Some((memory, entry))
}

/// `code` in executable memory, named for the profiler.
pub(super) fn publish_code(code: &[u8]) -> Option<CodeMemory> {
    let memory = CodeMemory::new(code)?;
    write_perf_map("js-native", memory.pointer() as usize, code, &[(0, code.len(), memory.pointer() as usize)]);
    Some(memory)
}
#[quench_macros::ext(LaneMethodOps1)]
impl LaneMethod {
    pub(crate) fn frame_reach(&self) -> usize { self.frame_reach }
    #[inline]
    pub(crate) fn recovery_space(&self) -> crate::dispatch_fast::LaneRecoverySpace { self.recovery_space }
    /// The registers of the function it runs, which an inlined callee's follow.
    pub(crate) fn caller_registers(&self) -> u16 {
        self.caller_registers
    }

    /// Whether its inlined frames' registers are in the activation's register file past the
    /// caller's (`LaneMethod::framed`).
    pub(crate) fn framed(&self) -> bool {
        self.framed
    }

    /// Its type summary, if its lowering made one and its entry cell has not withdrawn it (`lane_region::TypeSummary`).
    pub(crate) fn summary(&self) -> Option<&lane_region::TypeSummary> {
        if self.withdrawn.get() { None } else { self.summary.as_ref() }
    }

    /// The entry types its proven entry takes its parameters at, the types a direct caller proves its arguments have
    /// before it calls the proven entry (`call_frames`). Read through this one accessor, which the summary of the
    /// body's parameter types (`TypeSummary`) may come to back.
    pub(crate) fn entry_param_types(&self) -> Option<&[quench_runtime::typed_ir::Type]> {
        self.proven.as_ref().map(|(_, params)| &params[..])
    }

    /// Whether an entry, which costs a few hundred instructions the lane's own run of a
    /// short leaf never pays, has work to amortize it: a loop, an inlined call, or length
    /// (`Tiers::amortizing_instructions`). A short leaf runs in the lane, or inlined.
    pub(crate) fn amortizes_entry(&self) -> bool {
        self.amortizes
    }

    /// Whether a direct caller may call it (`LaneMethod::closed`).
    pub(crate) fn calls_only_natively(&self) -> bool {
        self.closed
    }
}
#[quench_macros::ext(LaneExitOps1)]
impl LaneExit {
    /// The caller PC a leave or completion is at, with a completion's value written to the
    /// register its record names, where a test reads a `Return`'s result.
    #[cfg(test)]
    pub(crate) fn settled(self, registers: &mut [Value], instructions: &[quench_runtime::bytecode::WideInstruction]) -> Option<usize> {
        if let Self::Returned { pc, value } = self {
            registers[usize::from(instructions[pc].register_a() & quench_runtime::bytecode::REGISTER_MASK)] = value;
        }
        self.caller_pc()
    }
    #[cfg(test)]
    pub(crate) fn caller_pc(self) -> Option<usize> {
        match self { Self::At(pc) | Self::Returned { pc, .. } | Self::Threw { pc } => Some(pc), Self::Entry | Self::Stub => Some(0), Self::Inlined { .. } | Self::Callee | Self::Terminated => None }
    }
    /// Where the activation resumes: an entry leave at its first record.
    #[inline]
    pub(crate) fn resumed(self) -> Self {
        if self.entered_nothing() { Self::At(0) } else { self }
    }
}
#[quench_macros::ext(CompiledVm2)]
impl Vm {
    /// Room for one more element of `array` (a dense array, `dense_array_length`, whose
    /// backing it owns alone and no prototype of which holds an index), so that OrdinarySet
    /// of the index at its length defines a plain element in place: the backing grows when
    /// full, storing, calling and collecting nothing. The answer, the room the backing holds,
    /// bounds the lengths an `i32` index reaches (`MAX_INDEXED_LENGTH`). `None` for any other
    /// array, and where collection is due, before or after a growth: the store leaves for
    /// the VM, which collects at its safepoint.
    pub(super) fn reserve_native_array_append(&mut self, array: Value) -> Option<usize> {
        if self.collection_due() { return None; }
        let length = self.dense_array_length(array)?;
        if length >= osr_loop::MAX_INDEXED_LENGTH || !self.prototypes_hold_no_index(array) { return None; }
        // A Number store logs nothing.
        let elements = self.record_array_store_mut_unlogged(array, Value::integer(0))?.elements_mut();
        if elements.owner_count() != 1 { return None; }
        // A double backing keeps its kind (`ArrayElements::reserve_double`).
        let (before, room) = if elements.is_double() {
            let before = elements.capacity();
            elements.reserve_double(1);
            (before, elements.capacity())
        } else {
            let elements = quench_runtime::vm::index::mutable_array_elements(elements);
            let before = elements.capacity();
            elements.reserve(1);
            (before, elements.capacity())
        };
        self.charge_payload_growth((room - before) * size_of::<Value>());
        (!self.collection_due()).then_some(room.min(osr_loop::MAX_INDEXED_LENGTH))
    }
}
