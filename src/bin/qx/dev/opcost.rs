//! The op fast-path costs, from the QC algebra's canonical `cost-of` evaluator.

use ql::hash::FastMap;
use ql::qc::algebra::Algebras;

#[derive(Default)]
pub struct OpCosts {
    costs: FastMap<String, u32>,
}
impl OpCosts {
    /// The op costs from the QC algebra this binary carries.
    pub fn load() -> Result<OpCosts, String> {
        let (costs, _) = Algebras::load()?.op_costs()?;
        Ok(OpCosts { costs: costs.into_iter().collect() })
    }

    /// The cost of op `name` (zero for an unknown op).
    pub fn of(&self, name: &str) -> u32 {
        self.costs.get(name).copied().unwrap_or(0)
    }
}
