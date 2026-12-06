use super::*;

/// The admitted loop region, or where the BaseJIT tier runs and the role analysis rejects a loop, the span of it:
/// the tier proves each operand where its row reads it and needs no roles.
pub(super) fn base_tier_fallback(
    admitted: Result<LoopRegion, RegionAnalysisFailure>,
    (decoded, start, end): (&[WideInstruction], usize, usize),
    (constants, live, header, backedge): (
        &[Value],
        Option<&std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
        u32,
        u32,
    ),
) -> Result<LoopRegion, RegionAnalysisFailure> {
    match admitted {
        Err(_)
            if crate::compiled::admission::tier_runs(&[crate::compiled::admission::Tier::Base]) =>
        {
            LoopRegion::span(decoded[start..=end].to_vec(), constants, live, header).ok_or(
                RegionAnalysisFailure {
                    reason: RegionRejection::RegionTooLarge,
                    pc: backedge,
                },
            )
        }
        admitted => admitted,
    }
}
