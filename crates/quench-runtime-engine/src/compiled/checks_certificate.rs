//! The hot-path checks certificate (`QUENCH_TRACE=jones`), purity's second count beside the row
//! share: each compiled body or region reports the run-time checks its code keeps, the places a
//! failed check leaves it. Its target is zero, every fact proved once at the edge and trusted in the
//! core; `tools/ir-gate.sh` sums the reports over the fixtures and the V8 v7 benches as "checks
//! total", which only shrinks.

/// A stitched body or loop region: its function, its kind and the PC of its first row. A recompile
/// of the same code reports the same key, so the census keeps the code that stays installed.
pub(crate) struct CompiledCode {
    pub(crate) function: u32,
    pub(crate) region: bool,
    pub(crate) head: u32,
}

/// The b-jit's row exits (`QUENCH_BJIT_EXITS`), a census of its own beside the checks: each exit edge of a
/// stitched body's or loop region's `rows` compiled rows, the branches a failed guard takes out of the
/// code (`base_region::link`). `tools/ir-gate.sh` keeps the last report of each code's key, sums them as
/// "bjit-exits total" and divides by the rows as "bjit-exits per-kilo-row"; both only shrink.
pub(crate) fn b_jit_exits(code: CompiledCode, exits: usize, rows: usize) {
    if !quench_runtime::trace::Channel::Jones.on() {
        return;
    }
    let kind = if code.region { "region" } else { "body" };
    eprintln!(
        "QUENCH_BJIT_EXITS function={} kind={kind} head={} exits={exits} rows={rows}",
        code.function, code.head
    );
}
