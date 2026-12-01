//! The native region a lane plan's lowering job makes (`plan_lane_method`).

use super::*;

#[quench_macros::ext(CompiledLanePlanningLoweredVm)]
impl Vm {
    /// The native region a lane job lowers, with its function taken out of it; a job that lowers nothing native is refused.
    fn lowered_native(
        &self,
        job: LoweringJob<'_>,
    ) -> Option<(lane_region::LoweredLane, ir::Function)> {
        let mut lowered = job.run().or_else(|| {
            refuse(self, Refusal::NothingNative);
            None
        })?;
        if lowered.region.native == 0 {
            refuse(self, Refusal::NothingNative);
            return None;
        }
        let native = std::mem::replace(&mut lowered.region.function, ir::Function::new());
        Some((lowered, native))
    }
}
