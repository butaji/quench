//! Whether a field site's statistics support speculating on it (`tier-decision-rule-v1`,
//! section 4). A site that fails reads in place through the VM's cache (`lane_region::field_probe`,
//! no exit) instead of guarding its shapes and leaving.

use super::tier_policy::{SPECULATION, Tiers};
use quench_rows::Ir;
use quench_rows::admission::{Admission, CodeBudget, admit};
use quench_rows::cost::{PER_MILLE, Runs};

/// What a site's record holds, with no per-execution counter: its executions are bounded below
/// by the entries its function made before planning (`LaneBodyTunables::warmup_entries`), its leaves are
/// the byte its leave path writes (`Vm::record_field_leave`), and each shape its cache holds past
/// the first was a miss of the one before it.
#[derive(Debug, PartialEq, Eq)]
pub struct SiteEvidence {
    pub hits: u32,
    pub misses: u32,
}

impl SiteEvidence {
    pub fn of(tiers: &Tiers, leaves: u8, shapes: usize) -> Self {
        let shape_misses = u32::try_from(shapes.saturating_sub(1)).unwrap_or(u32::MAX);
        let misses = u32::from(leaves).saturating_add(shape_misses);
        let executions = u32::from(tiers.lane_body.warmup_entries);
        Self {
            hits: executions.saturating_sub(misses),
            misses,
        }
    }

    /// The Beta(1 + hits, 1 + misses) posterior's mean and standard deviation.
    fn posterior(&self) -> (f64, f64) {
        let (a, b) = (f64::from(self.hits) + 1.0, f64::from(self.misses) + 1.0);
        let n = a + b;
        (a / n, (a * b / (n * n * (n + 1.0))).sqrt())
    }

    /// The posterior's lower 5% quantile of the rate at which the speculated fact holds.
    pub fn lower_quantile(&self) -> f64 {
        let (mean, deviation) = self.posterior();
        mean - SPECULATION.lower_quantile_z * deviation
    }

    /// Speculate (guard and exit) only where the cost model admits the guard (`Self::admission`).
    pub fn speculates(&self) -> bool {
        admit(&self.admission(), &mut CodeBudget(0)).is_ok()
    }

    /// The guard as a plan for one execution (`tier_policy::Speculation`): at the lower quantile of the rate the fact
    /// holds at, it saves the in-place read less the guard's read where the fact holds, and pays the exit's crossing
    /// over the in-place read where it fails. Both are expected Ir per execution, held in per mille so they stay
    /// whole. Admitted exactly where the rate exceeds the break-even `(exit - probe) / (exit - guard)`.
    fn admission(&self) -> Admission {
        let rate = self.lower_quantile().clamp(0.0, 1.0);
        let hit = (SPECULATION.probe_read_ir - SPECULATION.guard_read_ir).get() as f64;
        let miss = (SPECULATION.guard_exit_ir - SPECULATION.probe_read_ir).get() as f64;
        let per_mille = PER_MILLE as f64;
        Admission {
            remaining: Runs::ONE,
            saving: Ir::measured((rate * hit * per_mille).round() as u64),
            compile: Ir::ZERO,
            publish: Ir::ZERO,
            entry: Ir::ZERO,
            exit: Ir::measured(((1.0 - rate) * miss * per_mille).round() as u64),
            invalidation: Ir::ZERO,
            code: 0,
        }
    }
}
