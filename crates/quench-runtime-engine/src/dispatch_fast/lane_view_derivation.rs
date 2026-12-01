//! dispatch_fast: lane view derivation.
#![allow(unused_imports)]
use super::*;
#[cfg(feature = "jit")]
mod record_scan;
#[cfg(feature = "jit")]
use record_scan::{Scan, Scanned, scan_records};
#[cfg(feature = "jit")]
mod passes;
#[cfg(feature = "jit")]
use passes::Lane;

#[cfg(feature = "jit")]
pub(crate) fn derive_lane_view<'live>(
    function_id: u32,
    function: &Function,
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    kind: quench_runtime::bytecode::ProgramKind,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    sites: &[quench_runtime::bytecode::FieldSite],
    plan: crate::compiled::admission::RecordPlan,
    diagnostics: bool,
    proper_tail_calls: bool,
    tiers: &'static Tiers,
) -> LaneView {
    let mut lane = Lane::scan(function, constants, live, kind, plan, proper_tail_calls);
    lane.install_vector_regions(heap);
    lane.wasm_branch_tables();
    lane.specialize_sites(function_id, sites, (diagnostics, tiers));
    lane.specialize_script_handlers();
    lane.specialize_operators();
    let fused = lane.fuse_records();
    lane.fall_back_hazards(fused);
    lane.specialize_tail();
    lane.run_entries();
    lane.into_view(heap, sites, tiers)
}
