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
    /// The host's execution mode: written once at the edge (`set_mode`), read only as the
    /// facts below, so no row or tier body can branch on the mode itself.
    pub(in crate::vm) mode: ExecutionMode,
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

impl ExecutionState {
    /// The edge: the host selects the mode before guest code runs.
    pub fn set_mode(&mut self, mode: ExecutionMode) {
        self.mode = mode;
    }

    /// The selected mode, for host wiring (snapshots, Wasm compiles, worker spawns).
    pub fn mode(&self) -> ExecutionMode {
        self.mode
    }

    /// Fact: the program may interpret or compile source (not a closed native image).
    #[inline(always)]
    pub fn interprets(&self) -> bool {
        self.mode.allows_dynamic_execution()
    }

    /// Fact: the tiers may compile hot code while the program runs.
    #[inline(always)]
    pub fn compiles(&self) -> bool {
        self.mode.compiles()
    }

    /// Fact: some native code runs, linked ahead or compiled on demand.
    #[inline(always)]
    pub fn runs_native(&self) -> bool {
        self.mode.runs_native()
    }
}
