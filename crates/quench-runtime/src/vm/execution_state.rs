//! How a VM executes (`ExecutionState`).

use super::*;

/// How this VM executes: its execution mode, its interrupt and the host's statics.
#[quench_macros::test_visible]
pub struct ExecutionState {
    /// The host type's associated functions (`HostStatics::of`), the only host calls that
    /// are not methods of `host`.
    pub(crate) host_statics: crate::host::HostStatics,
    /// `Host::runs_lane`, read once: whether bodies run in the lane (`dispatch_fast`).
    pub runs_lane: bool,
    /// `Host::proper_tail_calls`, read once: whether a strict caller's terminal calls discard
    /// its activation, which every returning call site asks.
    pub proper_tail_calls: bool,
    /// Whether Wasm functions with a compiled denotation run as native code.
    pub mode: ExecutionMode,
    pub interrupt: crate::ExecutionInterrupt,
}

impl ExecutionState {
    /// The state of a VM just made.
    pub(super) fn new<H: crate::Host>(
        interrupt: crate::ExecutionInterrupt,
        host_statics: crate::host::HostStatics,
        host: &H,
    ) -> Self {
        Self {
            host_statics,
            runs_lane: host.runs_lane(),
            proper_tail_calls: host.proper_tail_calls(),
            mode: ExecutionMode::default(),
            interrupt,
        }
    }
}
