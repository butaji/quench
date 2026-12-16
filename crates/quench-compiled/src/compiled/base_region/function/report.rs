//! The js-jit trace's tallies of each built stitch: diagnostics only.

use super::*;

/// What a built stitch adds to the trace's totals: a body's rows and exits, or a region's span and
/// bytes with the time it took.
pub(super) fn tally(built: Result<&Body, &Refusal>, ending: Ending, (span, nanos): (u64, u64)) {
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
        (Err(refusal), Ending::Body) => *rejects.entry(format!("body: {refusal}")).or_default() += 1,
        (Err(refusal), Ending::Region) => {
            totals.rejected += 1;
            *rejects.entry(refusal.to_string()).or_default() += 1;
        }
    });
}

/// Tallies the build of `region` as `built`, which took `started` to make.
pub(super) fn tally_built(
    built: Result<&Body, &Refusal>,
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
