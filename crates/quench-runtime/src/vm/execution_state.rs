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
    /// Whether Wasm functions with a compiled denotation run as native code.
    pub mode: ExecutionMode,
    pub interrupt: crate::ExecutionInterrupt,
}

impl ExecutionState {
    /// The state of a VM just made.
    pub(super) fn new(
        interrupt: crate::ExecutionInterrupt,
        host_statics: crate::host::HostStatics,
        runs_lane: bool,
    ) -> Self {
        Self {
            host_statics,
            runs_lane,
            mode: ExecutionMode::default(),
            interrupt,
        }
    }
}
