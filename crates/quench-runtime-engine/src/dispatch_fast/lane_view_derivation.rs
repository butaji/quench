//! dispatch_fast: lane view derivation.
#![allow(unused_imports)]
use super::*;
#[cfg(feature = "lane")]
mod record_scan;
#[cfg(feature = "lane")]
use record_scan::{Scan, Scanned, scan_records};
#[cfg(feature = "lane")]
mod passes;
#[cfg(feature = "lane")]
use passes::Lane;

#[cfg(feature = "lane")]
pub(crate) fn derive_lane_view<'live, 'p>(
    function_id: u32,
    function: &Function,
    constants: &[Value],
    (heap, specializations): (
        quench_runtime::vm::tier_queries::HeapReads<'_>,
        &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    ),
    kind: quench_runtime::bytecode::ProgramKind,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    sites: &[quench_runtime::bytecode::FieldSite],
    plan: crate::compiled::admission::RecordPlan,
    proper_tail_calls: bool,
    typed: bool,
    tiers: &'static Tiers,
    placed: &dyn Fn(u32) -> Option<&'p quench_runtime::staged::lifetime::Placed>,
    publish: &dyn Fn(quench_runtime::staged::lifetime::PlacementColumns),
) -> LaneView {
    let mut lane = Lane::scan(function, constants, live, kind, plan, proper_tail_calls, typed);
    specialize_lane(
        &mut lane,
        function_id,
        (heap, specializations),
        sites,
        tiers,
        placed,
        publish,
    );
    lane.into_view(heap, sites, tiers, function_id)
}

/// The specialization passes of a scanned lane, in the order their facts depend on.
#[cfg(feature = "lane")]
fn specialize_lane<'p>(
    lane: &mut Lane,
    function_id: u32,
    (heap, specializations): (
        quench_runtime::vm::tier_queries::HeapReads<'_>,
        &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    ),
    sites: &[quench_runtime::bytecode::FieldSite],
    tiers: &'static Tiers,
    placed: &dyn Fn(u32) -> Option<&'p quench_runtime::staged::lifetime::Placed>,
    publish: &dyn Fn(quench_runtime::staged::lifetime::PlacementColumns),
) {
    lane.install_vector_regions(heap);
    lane.wasm_branch_tables();
    lane.specialize_sites(function_id, sites, tiers, specializations);
    lane.specialize_script_handlers();
    lane.specialize_operators(function_id, publish);
    let fused = lane.fuse_records();
    lane.fall_back_hazards(fused);
    lane.specialize_allocations(placed);
    lane.specialize_tail(super::quickening::SiteEdge::new(specializations, function_id));
    lane.run_entries();
}

/// A host without lane execution (`Execution::runs_lane`) derives no lane view.
#[cfg(not(feature = "lane"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn derive_lane_view<'live, 'p>(
    _: u32,
    _: &Function,
    _: &[Value],
    _: (
        quench_runtime::vm::tier_queries::HeapReads<'_>,
        &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    ),
    _: quench_runtime::bytecode::ProgramKind,
    _: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    _: &[quench_runtime::bytecode::FieldSite],
    _: crate::compiled::admission::RecordPlan,
    _: bool,
    _: bool,
    _: &'static Tiers,
    _: &dyn Fn(u32) -> Option<&'p quench_runtime::staged::lifetime::Placed>,
    _: &dyn Fn(quench_runtime::staged::lifetime::PlacementColumns),
) -> LaneView {
    unreachable!("a host without the base JIT runs no lane")
}
