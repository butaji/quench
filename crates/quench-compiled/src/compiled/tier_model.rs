//! The tier decision rule for a lane body's compile (`tier-decision-rule-v1`): a body moves to a deeper depth
//! once its runs reach the promotion threshold (`quench_rows::cost::threshold`, deterministic ski rental, see
//! `cost::next_depth`). The prices are the process's online totals (`vm::cost_facts`), and the per-op costs are
//! the calibrated table with the compile's wall share set for this machine (`compile_wall_permille`).

use super::admission::Tier;
use super::tier_policy::{Priors, Tiers};
use quench_rows::cost::{CostKind, CostTable, DependencyClass, PER_MILLE, Prices, Unit, entry_saving, threshold};
use quench_rows::depth::Depth;
use quench_rows::depth_state::{At, FromStencil, Capped, Stencil, UJit};
use quench_runtime::trace::Channel;
use quench_runtime::vm::cost_facts;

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

/// The future uses of a compile after `count` past ones (Lindy): `count / remaining_divisor`.
pub fn future_count(priors: &Priors, count: u64) -> u64 {
    count / priors.remaining_divisor
}

/// Whether a body of `ops` ops compiled quick moves to an optimizing compile after `entries` entries in all: the
/// entries to come (`future_count`) reach the threshold from the stencil depth the quick body stands at to full
/// facts. A quick body has no depth of its own; it is priced as the depth below the optimizing compile.
pub fn optimizes(tiers: &Tiers, ops: u64, entries: u32) -> bool {
    let (table, prices) = pricing(&tiers.priors);
    let runs = future_count(&tiers.priors, u64::from(entries));
    let unit = Unit::body(ops, DependencyClass::Shape);
    let decided = At::<Stencil>::quick(unit).promote(&table, &prices, runs, Capped::<UJit>::new());
    let installs = matches!(decided, FromStencil::Full(_));
    if installs {
        report_install(&table, &prices, unit, runs);
    }
    installs
}

/// `QUENCH_TRACE=laws`: an optimizing install the decision admitted, on `runs` future uses. Its threshold is the Ir the
/// promotion must repay: the entries `cost::threshold` names, at the saving an entry makes (`cost::entry_saving`).
#[cold]
#[inline(never)]
fn report_install(table: &CostTable, prices: &Prices, unit: Unit, runs: u64) {
    if !Channel::Laws.on() {
        return;
    }
    let saving = u64::try_from(entry_saving(table, unit, Depth::Stencil, Depth::Full)).unwrap_or(0);
    let repaid = match threshold(table, prices, unit, Depth::Stencil, Depth::Full) {
        u64::MAX => "never".to_owned(),
        entries => entries.saturating_mul(saving).to_string(),
    };
    eprintln!("QUENCH_INSTALL unit={} runs={runs} saving={saving} threshold={repaid}", unit.ops);
}
