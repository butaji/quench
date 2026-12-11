//! The hot-path checks certificate (`QUENCH_TRACE=jones`), purity's second count beside the row
//! share: each compiled body or region reports the run-time checks its code keeps, the places a
//! failed check leaves it. Its target is zero, every fact proved once at the edge and trusted in the
//! core; `tools/ir-gate.sh` sums the reports over the fixtures and the V8 v7 benches as "checks
//! total", which only shrinks.

/// The b-jit's row exits (`QUENCH_BJIT_EXITS`), a census of its own beside the checks: each exit edge of a
/// stitched body's or loop region's rows, the branches a failed guard takes out of the code
/// (`base_region::link`). `tools/ir-gate.sh` sums them as "bjit-exits total", which only shrinks.
pub(crate) fn b_jit_exits(function: u32, region: bool, exits: usize) {
    if !quench_runtime::trace::Channel::Jones.on() {
        return;
    }
    let kind = if region { "region" } else { "body" };
    eprintln!("QUENCH_BJIT_EXITS function={function} kind={kind} exits={exits}");
}
