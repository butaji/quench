//! The tier decision rule for a lane body's compile (`tier-decision-rule-v1`, sections 1, 3, 5):
//! a compile is admitted where the model's net gain in Ir is positive under the credible lower
//! bound of the entries to come. The numbers it reads are the VM's `Tiers::priors` (the calibrated
//! cost table). The compile and the plan are priced by their work (IR instructions), not timed: what
//! is compiled then repeats from run to run, under callgrind and the virtual clock alike (policies
//! follow work, not wall time).

use super::tier_policy::{PER_MILLE, Priors, Tiers};
use quench_rows::cost::CostKind;

/// What the model knows of one function at a decision point.
pub struct Observed {
    /// Bytecodes of straight-line work per entry.
    pub length: u64,
    /// Bytecodes per entry inside its loops that the interpreter still runs (trip means times spans).
    pub loop_work: u64,
    /// Entries so far.
    pub entries: u32,
    /// IR instructions of the planned body.
    pub ir: usize,
}

/// The part per thousand of a compile's time that waits on the running program: the table's
/// `CompileWallShare` where the process has a second core for the code generator's thread, all of it
/// where it has one (the compile then takes the program's own time).
const SINGLE_CORE: usize = 1;

pub fn compile_wall_permille(priors: &Priors) -> u64 {
    static SECOND_CORE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let second_core = *SECOND_CORE.get_or_init(|| {
        std::thread::available_parallelism().is_ok_and(|cores| cores.get() > SINGLE_CORE)
    });
    if second_core {
        priors.costs.get(CostKind::CompileWallShare)
    } else {
        PER_MILLE
    }
}

/// What a body of `ir` instructions costs the running program before it runs, in Ir: its plan
/// (`plan_per_ir`, all on the program's thread; 0 once the plan is made) and the wall share of its
/// compile (`compile_per_ir`).
pub fn outlay_ir(ir: usize, plan_per_ir: u64, compile_per_ir: u64, wall_permille: u64) -> u64 {
    ir as u64 * (plan_per_ir + compile_per_ir * wall_permille / PER_MILLE)
}

/// The future uses of a compile after `count` past ones (Lindy): `count / remaining_divisor`.
pub fn future_count(priors: &Priors, count: u64) -> u64 {
    count / priors.remaining_divisor
}

/// The net gain in Ir of a compile: `future` uses to come, each saving `saved` Ir, less the
/// `outlay` the compile and its entry cost the program. Exact: no product saturates.
pub fn net_gain_ir(future: u64, saved: u64, outlay: u64) -> i128 {
    i128::from(future) * i128::from(saved) - i128::from(outlay)
}

/// Whether a body compiled quick moves to an optimizing compile after `observed.entries` entries
/// in all: the entries to come (`remaining_divisor`) at the optimized body's extra saving per
/// bytecode (`QuickPerBytecode` over `AheadPerBytecode`) repay its plan and compile.
pub fn optimizes(tiers: &Tiers, observed: &Observed) -> bool {
    let priors = &tiers.priors;
    let saved_per_bytecode = priors
        .costs
        .get(CostKind::QuickPerBytecode)
        .saturating_sub(priors.costs.get(CostKind::AheadPerBytecode));
    let work = observed.length + observed.loop_work;
    let outlay = outlay_ir(
        observed.ir,
        priors.costs.get(CostKind::PlanPerIr),
        priors.costs.get(CostKind::CompilePerIr),
        compile_wall_permille(priors),
    );
    net_gain_ir(
        future_count(priors, u64::from(observed.entries)),
        work.saturating_mul(saved_per_bytecode),
        outlay,
    ) > 0
}
