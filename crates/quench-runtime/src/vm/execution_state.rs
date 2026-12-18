//! How a VM executes (`ExecutionState`).

use super::*;

/// How this VM executes: its execution mode, its interrupt and the host's statics.
#[quench_macros::test_visible]
pub struct ExecutionState {
    /// The host type's associated functions (`HostStatics::of`), the only host calls that
    /// are not methods of `host`.
    pub(crate) host_statics: crate::host::HostStatics,
    /// The host's execution mode: written once at the edge (`set_mode`), read only as the
    /// facts below, so no row or tier body can branch on the mode itself.
    pub(in crate::vm) mode: ExecutionMode,
    pub interrupt: crate::ExecutionInterrupt,
}

impl ExecutionState {
    /// The state of a VM just made.
    pub(super) fn new(
        interrupt: crate::ExecutionInterrupt,
        host_statics: crate::host::HostStatics,
    ) -> Self {
        Self {
            host_statics,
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn interprets(&self) -> bool {
        self.mode.allows_dynamic_execution()
    }

    /// Fact: the tiers may compile hot code while the program runs.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn compiles(&self) -> bool {
        self.mode.compiles()
    }

    /// A Wasm branch table can bypass the general interpreter's jump accounting.
    /// Native tiers also require entry metadata before any back edge is taken.
    #[inline]
    pub fn loop_demand(&self, kind: crate::bytecode::ProgramKind) -> crate::bytecode::LoopDemand {
        use crate::bytecode::{LoopDemand, ProgramKind};
        if self.runs_native() || kind == ProgramKind::Wasm {
            LoopDemand::AtEntry
        } else {
            LoopDemand::TakenEdges
        }
    }

    /// Fact: some native code runs, linked ahead or compiled on demand.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn runs_native(&self) -> bool {
        self.mode.runs_native()
    }
}
