//! The hot-path checks certificate (`QUENCH_TRACE=jones`), purity's second count beside the row
//! share: each compiled body or region reports the run-time checks its code keeps, the places a
//! failed check leaves it. Its target is zero, every fact proved once at the edge and trusted in the
//! core; `tools/ir-gate.sh` sums the reports over the fixtures and the V8 v7 benches as "checks
//! total", which only shrinks.

/// The checks of a b-jit body or loop region: each exit edge of its body rows, the branches a
/// failed guard takes out of the stitched code (`base_region::link`).
pub(crate) fn b_jit(function: u32, region: bool, edges: usize) {
    if !quench_runtime::trace::Channel::Jones.on() {
        return;
    }
    let kind = if region { "row-exit-region" } else { "row-exit" };
    eprintln!("QUENCH_CHECKS tier=b-jit function={function} checks={edges} facts=[{kind}:{edges}]");
}
