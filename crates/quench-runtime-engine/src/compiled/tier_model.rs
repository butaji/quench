//! The tier decision rule for a lane body's compile (`tier-decision-rule-v1`, sections 1, 3, 5):
//! a compile is admitted where the model's net gain in nanoseconds is positive under the
//! credible lower bound of the entries to come. The thresholds it replaced are gone; the
//! numbers it reads are the VM's `Tiers::priors`. The compile and the plan are priced by their work (IR
//! instructions), not timed: what is compiled then repeats from run to run, under callgrind and
//! the virtual clock alike (policies follow work, not wall time).

use super::tier_policy::{PER_MILLE, Priors, Tiers};
#[allow(unused_imports)]
use crate::ext_traits::*;

/// What the model knows of one function at a decision point.
pub(crate) struct Observed {
    /// Bytecodes of straight-line work per entry.
    pub(crate) length: u64,
    /// Bytecodes per entry inside its loops that the interpreter still runs (trip means times spans).
    pub(crate) loop_work: u64,
    /// Entries so far.
    pub(crate) entries: u32,
    /// Native runs of its loops that run in a region entered from the lane, over all entries:
    /// each a crossing the body removes, while the loop's own work is native already.
    pub(crate) region_runs: u64,
    /// IR instructions of the planned body.
    pub(crate) ir: usize,
    /// It calls itself back (`lane_facts::recursion_cycle`): a u-jit body's entries inside a call tree are its own
    /// direct calls, so no entry of it pays `body_entry_ns`.
    pub(crate) recursive: bool,
}

/// The part per thousand of a compile's time that waits on the running program: the prior's
/// where the process has a second core for the code generator's thread, all of it where it
/// has one (the compile then takes the program's own time).
const SINGLE_CORE: usize = 1;

pub(crate) fn compile_wall_permille(priors: &Priors) -> u64 {
    static SECOND_CORE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let second_core = *SECOND_CORE.get_or_init(|| {
        std::thread::available_parallelism().is_ok_and(|cores| cores.get() > SINGLE_CORE)
    });
    if second_core {
        priors.compile_wall_permille
    } else {
        PER_MILLE
    }
}

/// What a body of `ir` instructions costs the running program before it runs: its plan
/// (`plan_ns`, all on the program's thread; 0 once the plan is made) and the wall share of its compile.
pub(crate) fn outlay_ns(
    ir: usize,
    plan_ns_per_ir: u64,
    compile_ns_per_ir: u64,
    wall_permille: u64,
) -> u64 {
    ir as u64 * (plan_ns_per_ir + compile_ns_per_ir * wall_permille / PER_MILLE)
}

/// The interpreter's time in ns over `work` bytecodes that code taking `share` per mille of it
/// per bytecode leaves to the interpreter: the work at `interpreter_ns`, less the share the code
/// still takes. Loop regions (`loop_model`) and lane bodies both save this much per iteration or entry.
pub(crate) fn interpreted_ns(interpreter_ns: u64, work: u64, share: u64) -> u64 {
    work * interpreter_ns * (PER_MILLE - share) / PER_MILLE
}

/// The future uses of a compile after `count` past ones (Lindy): `count / remaining_divisor`.
pub(crate) fn future_count(priors: &Priors, count: u64) -> u64 {
    count / priors.remaining_divisor
}

/// The net gain in ns of a compile: `future` uses to come, each saving `saved` ns, less the
/// `outlay` the compile and its entry cost the program. Exact: no product saturates.
pub(crate) fn net_gain_ns(future: u64, saved: u64, outlay: u64) -> i128 {
    i128::from(future) * i128::from(saved) - i128::from(outlay)
}


/// The tier the model picks for a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Neither tier pays yet: it counts on.
    Interpreter,
    /// b-jit, for good: each entry of a u-jit body would save no more than a b-jit body's, so
    /// no number of entries repays a u-jit compile over it.
    Base,
    /// u-jit: its net gain is positive, and it saves more per entry than a b-jit body would.
    Ultra,
}

/// Whether a body compiled quick moves to an optimizing compile after `observed.entries` entries
/// in all: the entries to come (`remaining_divisor`) at the optimized body's extra saving per
/// entry repay its plan and compile.
pub(crate) fn optimizes(tiers: &Tiers, observed: &Observed) -> bool {
    optimizes_under(&tiers.priors, observed)
}

fn optimizes_under(priors: &Priors, observed: &Observed) -> bool {
    repays_over(priors, priors.quick_body_share, observed)
}

/// Whether the b-jit body the default mode started `observed` on (`LaneBodyHistory::base_first`) moves to
/// u-jit after `observed.entries` completions: the entries to come at the u-jit body's extra saving per
/// entry over the b-jit body's repay the u-jit plan and compile.
pub(crate) fn promotes(tiers: &Tiers, observed: &Observed) -> bool {
    !tiers.admits_all && repays_over(&tiers.priors, tiers.priors.base_body_share, observed)
}

/// Whether an optimizing u-jit compile repays over a body that takes `share` per mille of the
/// interpreter's time: the entries to come (`remaining_divisor`) at the extra saving repay its plan and compile.
fn repays_over(priors: &Priors, share: u64, observed: &Observed) -> bool {
    let work = (observed.length + observed.loop_work) * priors.interpreter_ns;
    let gain = work * share.saturating_sub(priors.body_share) / PER_MILLE;
    let outlay = outlay_ns(
        observed.ir,
        priors.plan_ns_per_ir,
        priors.compile_ns_per_ir,
        compile_wall_permille(priors),
    );
    net_gain_ns(
        future_count(priors, u64::from(observed.entries)),
        gain,
        outlay,
    ) > 0
}


#[cfg(test)]
mod tests {
    use super::*;


    

    fn observed(
        length: u64,
        loop_work: u64,
        entries: u32,
        region_runs: u64,
        ir: usize,
    ) -> Observed {
        Observed {
            length,
            loop_work,
            entries,
            region_runs,
            ir,
            recursive: false,
        }
    }







}
