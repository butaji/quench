//! The facts a compiled lane method and a lane exit answer for the lane's callers.

use super::*;

#[quench_macros::ext(LaneMethodOps1)]
impl LaneMethod {
    pub fn frame_reach(&self) -> usize {
        self.frame_reach
    }
    #[inline]
    pub fn recovery_space(&self) -> crate::compiled::lane_interface::LaneRecoverySpace {
        self.recovery_space
    }
    /// The registers of the function it runs, which an inlined callee's follow.
    pub fn caller_registers(&self) -> u16 {
        self.caller_registers
    }

    /// Whether its inlined frames' registers are in the activation's register file past the
    /// caller's (`LaneMethod::framed`).
    pub fn framed(&self) -> bool {
        self.framed
    }

    /// Its type summary, if its lowering made one and its entry cell has not withdrawn it (`lane_region::TypeSummary`).
    pub fn summary(&self) -> Option<&region_facts::TypeSummary> {
        if self.withdrawn.get() {
            None
        } else {
            self.summary.as_ref()
        }
    }

    /// The entry types its proven entry takes its parameters at, the types a direct caller proves its arguments have
    /// before it calls the proven entry (`call_frames`). Read through this one accessor, which the summary of the
    /// body's parameter types (`TypeSummary`) may come to back.
    pub fn entry_param_types(&self) -> Option<&[quench_runtime::typed_ir::Type]> {
        self.proven.as_ref().map(|(_, params)| &params[..])
    }

    /// Whether an entry, which costs a few hundred instructions the lane's own run of a
    /// short leaf never pays, has work to amortize it: a loop, an inlined call, or length
    /// (`EntryWork::amortizes`). A short leaf runs in the lane, or inlined.
    pub fn amortizes_entry(&self) -> bool {
        self.amortizes
    }

    /// Whether a direct caller may call it (`LaneMethod::closed`).
    pub fn calls_only_natively(&self) -> bool {
        self.closed
    }
}

#[quench_macros::ext(LaneExitOps1)]
impl LaneExit {
    /// The caller PC a leave or completion is at, with a completion's value written to the
    /// register its record names, where a test reads a `Return`'s result.
    #[cfg(feature = "test-support")]
    pub fn settled(
        self,
        registers: &mut [Value],
        instructions: &[quench_runtime::bytecode::WideInstruction],
    ) -> Option<usize> {
        if let Self::Returned { pc, value } = self {
            registers[usize::from(
                instructions[pc].register_a().raw() & quench_runtime::bytecode::REGISTER_MASK,
            )] = value;
        }
        self.caller_pc()
    }
    #[cfg(feature = "test-support")]
    pub fn caller_pc(self) -> Option<usize> {
        match self {
            Self::At(pc) | Self::Returned { pc, .. } | Self::Threw { pc } | Self::Retired { pc, .. } => {
                Some(pc)
            }
            Self::Entry | Self::Stub => Some(0),
            Self::Inlined { .. } | Self::Callee | Self::Terminated => None,
        }
    }
    /// Where the activation resumes: an entry leave at its first record.
    #[inline]
    pub fn resumed(self) -> Self {
        if self.entered_nothing() {
            Self::At(0)
        } else {
            self
        }
    }
}
