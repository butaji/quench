//! The pricing a lane body's promotion reads (`tier_machine::decide`): the prices are the process's online totals
//! (`vm::cost_facts`), and the per-op costs are the calibrated table with the compile's wall share set for this
//! machine (`compile_wall_permille`).

use super::admission::Tier;
use super::tier_policy::Priors;
use quench_rows::cost::{CostTable, PER_MILLE, Prices};
use quench_rows::depth::Depth;
use quench_runtime::vm::cost_facts;

/// The part per thousand of a compile's time that waits on the running program: the table's
/// `CompileWallShare` where the process has a second core for the code generator's thread, all of it
/// where it has one (the compile then takes the program's own time).
const SINGLE_CORE: usize = 1;

pub fn compile_wall_permille(priors: &Priors) -> u64 {
    struct SecondCore;

    impl quench_stack::lazy::Block for SecondCore {
        type Source = ();
        type Ready = bool;
        type Ctx<'c> = ();
        type Error = std::convert::Infallible;

        fn materialize((): &(), (): ()) -> Result<bool, Self::Error> {
            Ok(std::thread::available_parallelism().is_ok_and(|cores| cores.get() > SINGLE_CORE))
        }
    }

    static SECOND_CORE: quench_stack::lazy::SharedLazy<SecondCore> =
        quench_stack::lazy::SharedLazy::new(());
    let second_core = *SECOND_CORE
        .demand(())
        .unwrap_or_else(|never| match *never {});
    if second_core {
        priors.costs.compile_wall_share()
    } else {
        PER_MILLE
    }
}

/// The table and prices the promotion rule reads on this process, now.
pub fn pricing(priors: &Priors) -> (CostTable, Prices) {
    (priors.priced(compile_wall_permille(priors)), cost_facts::prices())
}

/// The depth a lane body of `tier` runs at: stencils for the b-jit body, full facts for the Cranelift one.
pub const fn depth_of(tier: Tier) -> Depth {
    match tier {
        Tier::Base => Depth::Stencil,
        Tier::Ahead => Depth::Full,
    }
}
