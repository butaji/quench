//! Cost semantics: a row's cost in exact instructions (Ir), calibrated against the cost table. Cost adds along
//! composition, so the cheapest plan is an argmin over sums.

use core::ops::Add;

/// Instructions retired (exact Ir).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cost {
    pub ir: u64,
}

impl Cost {
    pub const ZERO: Cost = Cost { ir: 0 };
    pub const fn ir(ir: u64) -> Self {
        Self { ir }
    }
    /// `self` run `times` times (a kernel body over its trip count).
    pub const fn times(self, times: u64) -> Self {
        Self {
            ir: self.ir.saturating_mul(times),
        }
    }
}

impl Add for Cost {
    type Output = Cost;
    fn add(self, other: Cost) -> Cost {
        Cost {
            ir: self.ir.saturating_add(other.ir),
        }
    }
}

/// One bench's measured cost per tier, in the order the tiers are written: a lower tier costs more.
#[derive(Clone, Copy, Debug)]
pub struct Measured {
    pub bench: &'static str,
    pub interp: Cost,
    pub bjit: Cost,
    pub ujit: Cost,
    pub aot: Option<Cost>,
    pub default: Cost,
}

/// The tier order holds for one bench: no-jit >= b-jit >= u-jit >= aot, and default is the cheapest of them.
pub const fn order_holds(m: &Measured) -> bool {
    let (interp, bjit, ujit, default) = (m.interp.ir, m.bjit.ir, m.ujit.ir, m.default.ir);
    let aot_holds = match m.aot {
        Some(aot) => aot.ir <= ujit,
        None => true,
    };
    bjit <= interp
        && ujit <= bjit
        && aot_holds
        && default <= interp
        && default <= bjit
        && default <= ujit
}

/// One tier's predicted cost of running a body, in the unit of its fields (the caller's: ns, or Ir).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierCost {
    pub tier: crate::projection::Tier,
    /// Predicted cost of one execution's work in the tier.
    pub per_run: u64,
    /// Cost each execution pays to enter the tier's body.
    pub entry: u64,
    /// One-time cost of making the tier's code.
    pub compile: u64,
    /// Predicted executions the cost is spread over.
    pub runs: u64,
}

impl TierCost {
    /// The whole cost over the predicted runs: the compile, then each run's entry and work.
    pub const fn total(self) -> u64 {
        self.compile.saturating_add(
            self.runs
                .saturating_mul(self.entry.saturating_add(self.per_run)),
        )
    }
}

/// The tier that runs the body cheapest: the least `TierCost::total`. A tie goes to the earlier
/// entry, so `costs` lists the lower tier first (no-jit, b-jit, u-jit, aot). An empty `costs` picks the
/// interpreter, which needs no compile and no entry.
pub fn pick(costs: &[TierCost]) -> crate::projection::Tier {
    costs
        .iter()
        .enumerate()
        .min_by_key(|(order, cost)| (cost.total(), *order))
        .map_or(crate::projection::Tier::Interp, |(_, cost)| cost.tier)
}

/// The index of the first bench that breaks the tier order, if any.
pub const fn first_violation(table: &[Measured]) -> Option<usize> {
    let mut i = 0;
    while i < table.len() {
        if !order_holds(&table[i]) {
            return Some(i);
        }
        i += 1;
    }
    None
}
