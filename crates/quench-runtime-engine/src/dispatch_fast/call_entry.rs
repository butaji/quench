//! How a plain lane call enters a frameless target (`ScriptCallTarget::entry`).

pub(crate) use quench_runtime::vm::engine_types::CallEntry;

pub(crate) use crate::compiled::lane_methods::CallEntryOps1;

#[quench_macros::ext(CallEntryOps2)]
impl CallEntry {
    /// Whether a plain call's activation of the target holds its registers alone: the
    /// entries whose calls a read answers activate like `Activates` once the read misses,
    /// which is the activation a lane body's inlined call materializes
    /// (`body_inlined_activation_in_lane`).
    pub(crate) fn activates_registers_only(self) -> bool {
        self.activates()
            || matches!(
                self,
                Self::Reads
                    | Self::ReadsElement
                    | Self::ForwardsRead
                    | Self::ReadsCapture
                    | Self::ReadsThis
            )
    }
}

#[quench_macros::ext(CallEntryOps3)]
impl CallEntry {
    /// An entry another program's call activates frameless (`Vm::cross_call_entry`): a plain
    /// or keeping activation, which `activate_keeping_in_lane` enters across programs.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn activates_across(self) -> bool {
        matches!(
            self,
            Self::Activates
                | Self::Keeps
                | Self::Gathers
                | Self::Leaf
                | Self::CaptureLeaf
                | Self::ContextLeaf
                | Self::ThisLeaf
        )
    }

    /// Whether another program's call of this target takes a frame (the frame call row): it neither
    /// activates across programs nor runs in an environment activation.
    #[inline]
    pub(crate) fn takes_frame_across(self) -> bool {
        !self.activates_across() && self != Self::Environment
    }

    /// A body a call answers by reading alone (`lane_call_leaf_read`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn reads(self) -> bool {
        matches!(
            self,
            Self::Reads | Self::ReadsElement | Self::ReadsCapture | Self::ReadsThis
        )
    }

    /// A body whose call a read answers (`call_read_in_lane`): its own read, or a forwarded one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn answered_by_read(self) -> bool {
        self.reads() || self == Self::ForwardsRead
    }
}
