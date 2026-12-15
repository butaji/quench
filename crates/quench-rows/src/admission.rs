//! Admission as a pure cost model: a plan is worth installing only if what it saves over the iterations left pays
//! for compiling, publishing, entering, exiting and (once) invalidating it, within the code budget. `admit` is the
//! only way to get an `Admitted`, and `Registry::install` takes one: an install that skipped the model does not type.

use crate::{Ir, cost::Runs};

/// What installing one plan costs and saves, all in exact Ir (and code bytes).
#[derive(Clone, Copy, Debug)]
pub struct Admission {
    /// Iterations (calls, loop trips) the plan is expected to run from now.
    pub remaining: Runs,
    /// Ir saved per iteration against the tier below.
    pub saving: Ir,
    pub compile: Ir,
    pub publish: Ir,
    /// Ir to enter and to leave the plan, per iteration.
    pub entry: Ir,
    pub exit: Ir,
    /// Ir to retire the plan if its evidence goes stale.
    pub invalidation: Ir,
    /// Bytes of code the plan adds.
    pub code: u32,
}

/// The code a tier may still add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeBudget(pub u32);

/// Proof that a plan passed the cost model. No public constructor.
#[derive(Debug)]
pub struct Admitted {
    pub(crate) gain: Ir,
}

impl Admitted {
    /// Net Ir the plan is expected to save.
    pub const fn gain(&self) -> Ir {
        self.gain
    }
}

/// Why a plan was not admitted: data for the refusal census, never a fallback path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// remaining × (saving − entry − exit) does not pay compile + publish + invalidation.
    Unprofitable { saved: Ir, paid: Ir },
    /// The plan's code does not fit the budget left.
    OverBudget { code: u32, left: u32 },
}

/// Admits a plan iff remaining × saving > compile + publish + remaining × (entry + exit) + invalidation, and its
/// code fits `budget`; spends the budget on admission.
pub fn admit(plan: &Admission, budget: &mut CodeBudget) -> Result<Admitted, Declined> {
    if plan.code > budget.0 {
        return Err(Declined::OverBudget {
            code: plan.code,
            left: budget.0,
        });
    }
    let saved = plan.saving * plan.remaining;
    let crossings = (plan.entry + plan.exit) * plan.remaining;
    let paid = plan.compile + plan.publish + crossings + plan.invalidation;
    if saved <= paid {
        return Err(Declined::Unprofitable { saved, paid });
    }
    budget.0 -= plan.code;
    Ok(Admitted {
        gain: saved - paid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(remaining: u64, saving: u64, code: u32) -> Admission {
        Admission {
            remaining: Runs::measured(remaining),
            saving: Ir::measured(saving),
            compile: Ir::measured(50_000),
            publish: Ir::measured(2_000),
            entry: Ir::measured(10),
            exit: Ir::measured(10),
            invalidation: Ir::measured(1_000),
            code,
        }
    }

    #[test]
    fn a_hot_plan_pays_for_itself() {
        let mut budget = CodeBudget(4096);
        let admitted = admit(&plan(10_000, 100, 1024), &mut budget).expect("hot");
        assert_eq!(admitted.gain(), Ir::measured(10_000 * 80 - 53_000));
        assert_eq!(budget, CodeBudget(3072));
    }

    #[test]
    fn a_cold_plan_or_one_whose_crossings_eat_the_saving_is_declined() {
        let mut budget = CodeBudget(4096);
        assert!(matches!(
            admit(&plan(100, 100, 64), &mut budget),
            Err(Declined::Unprofitable { .. })
        ));
        assert!(matches!(
            admit(&plan(1_000_000, 20, 64), &mut budget),
            Err(Declined::Unprofitable { .. })
        ));
        assert_eq!(budget, CodeBudget(4096));
    }

    #[test]
    fn code_past_the_budget_is_declined() {
        let mut budget = CodeBudget(512);
        assert_eq!(
            admit(&plan(10_000, 100, 1024), &mut budget).unwrap_err(),
            Declined::OverBudget {
                code: 1024,
                left: 512
            }
        );
    }
}
