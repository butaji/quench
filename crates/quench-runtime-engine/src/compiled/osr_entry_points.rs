//! The loop tier's OSR entry points: the run a region reports to the VM's tier events, the
//! region analysis that finds a loop's candidate, and the admission gate of a loop's region.

use super::*;

/// Counts a lane-ABI region's run of `region` that ended in `run`, `lent` the payload, in the VM's tier events.
pub(super) fn note_osr_run(
    events: &quench_runtime::vm::tier_events::TierEvents,
    run: &RegionRun,
    region: &LoopRegion,
    lent: bool,
) {
    use quench_runtime::vm::tier_events::Event;
    let inlined = !run.nested && matches!(run.exit, LaneExit::Inlined { .. });
    for (event, happened) in [
        (Event::OsrLent, lent),
        (Event::OsrExited, run.left(region)),
        (Event::OsrInlined, inlined),
    ] {
        if happened {
            events.record(event);
        }
    }
}

/// Analyze a loop candidate through the shared region compiler's OSR mode.
/// Analyze a loop candidate and preserve the function PC that blocked admission.
pub(crate) fn analyze_osr_region_detailed(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[quench_runtime::value::Value],
    sites: &[quench_runtime::bytecode::FieldSite],
    live: Option<&std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    backedge: u32,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    osr_loop::region(
        function,
        decoded,
        constants,
        sites,
        live,
        header,
        backedge,
        method_calls,
        native_call,
    )
}

/// Whether the loop tier compiles regions under `policy`: `admission::may_compile` for a region.
pub(crate) fn loop_tier_compiles(policy: quench_runtime::MemoryPolicy) -> bool {
    admission::specialize(admission::UnitRequest {
        kind: admission::UnitKind::Region(policy),
        facts: Default::default(),
    })
    .compiled()
    .is_some()
}
