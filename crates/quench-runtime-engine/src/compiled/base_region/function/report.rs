//! The trace of an image body's planned steps (`report_steps`): diagnostics only.

use super::*;

/// Prints each record of an image body whose rows call a general step helper (`Step`, `VmStep`), with its
/// opcode and step kind: what an image needs the interpreter's semantics for (the aot-lanes trace).
pub(super) fn report_steps(layout: &Layout, program: &ResidualProgram, singles: &[Planned]) {
    let code: Vec<_> = program
        .function(layout.id as usize)
        .instructions()
        .collect();
    for (k, helper) in singles
        .iter()
        .enumerate()
        .filter_map(|(k, row)| steps(row).map(|helper| (k, helper)))
    {
        match layout.origins.get(k) {
            Some(crate::compiled::lane_unit::Origin::Caller(pc)) => {
                let name = code.get(*pc as usize).map_or("?", |instruction| {
                    quench_runtime::bytecode::Op::NAMES[instruction.op() as usize]
                });
                eprintln!(
                    "aot-lanes: step record {} pc {pc} {name} {helper}",
                    layout.id
                );
            }
            _ => eprintln!(
                "aot-lanes: step record {} row {k} inlined {helper}",
                layout.id
            ),
        }
    }
}

/// What a built stitch adds to the trace's totals: a body's rows and exits, or a region's span and
/// bytes with the time it took.
pub(super) fn tally(built: &Result<Body, String>, ending: Ending, (span, nanos): (u64, u64)) {
    note(|totals, rejects| match (built, ending) {
        (Ok(body), Ending::Body) => {
            totals.bodies += 1;
            totals.covered += body.covered as u64;
            totals.exits += body.exits as u64;
        }
        (Ok(body), Ending::Region) => {
            totals.regions += 1;
            totals.ops += span;
            totals.bytes += body.code.len() as u64;
            totals.nanos += nanos;
        }
        (Err(name), Ending::Body) => *rejects.entry(format!("body: {name}")).or_default() += 1,
        (Err(name), Ending::Region) => {
            totals.rejected += 1;
            *rejects.entry(name.clone()).or_default() += 1;
        }
    });
}

/// Tallies the build of `region` as `built`, which took `started` to make.
pub(super) fn tally_built(
    built: &Result<Body, String>,
    region: &LoopRegion,
    ending: Ending,
    started: std::time::Instant,
) {
    tally(
        built,
        ending,
        (
            u64::from(region.backedge - region.header) + 1,
            started.elapsed().as_nanos() as u64,
        ),
    );
}
