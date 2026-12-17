//! The cost model (spec concept 6): machine-independent counts of the work a kernel row or a
//! residual function does, and one scalar, `units()`, that weighs them.
//!
//! Decisions are made in units, never in nanoseconds. The counts are the facts; the weights
//! below are placeholders that another pass calibrates against callgrind instruction counts.
//! Each kernel row's cost is derived from its effect class and result type (`Prim::cost`), so
//! the kernel table is the only list of rows. A residual function's cost is in `residual`.

pub mod residual;

use crate::kernel::{Effect, Prim};

/// Units of one ALU or compare operation (the base of the scale).
pub const OPS_WEIGHT: u64 = 1;
/// Units of one cell load.
pub const LOADS_WEIGHT: u64 = 2;
/// Units of one cell store.
pub const STORES_WEIGHT: u64 = 2;
/// Units of one branch taken or tested.
pub const BRANCHES_WEIGHT: u64 = 2;
/// Units of one residual function call (with its return).
pub const CALLS_WEIGHT: u64 = 5;
/// Units of one allocation, before its bytes.
pub const ALLOCS_WEIGHT: u64 = 10;
/// Bytes of allocation per unit of `alloc_bytes` (one unit per 16 bytes).
pub const ALLOC_BYTES_PER_UNIT: u64 = 16;
/// Bytes of one word: the size of a tuple slot, a cell slot and a closure capture.
pub const WORD_BYTES: u64 = 8;

/// Counts of work. Addition is field-wise; `units()` is the weighted sum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    /// ALU and compare operations.
    pub ops: u64,
    /// Cell loads.
    pub loads: u64,
    /// Cell stores.
    pub stores: u64,
    /// Branches tested.
    pub branches: u64,
    /// Residual function calls (each with its return).
    pub calls: u64,
    /// Allocations (a count, not bytes).
    pub allocs: u64,
    /// Bytes allocated.
    pub alloc_bytes: u64,
}

impl Cost {
    pub const ZERO: Self = Self {
        ops: 0,
        loads: 0,
        stores: 0,
        branches: 0,
        calls: 0,
        allocs: 0,
        alloc_bytes: 0,
    };

    /// This cost repeated `k` times.
    #[must_use]
    pub fn scale(self, k: u64) -> Self {
        Self {
            ops: self.ops.saturating_mul(k),
            loads: self.loads.saturating_mul(k),
            stores: self.stores.saturating_mul(k),
            branches: self.branches.saturating_mul(k),
            calls: self.calls.saturating_mul(k),
            allocs: self.allocs.saturating_mul(k),
            alloc_bytes: self.alloc_bytes.saturating_mul(k),
        }
    }

    /// The scalar the model compares by: the counts weighted by the `*_WEIGHT` constants.
    #[must_use]
    pub fn units(&self) -> u64 {
        self.ops
            .saturating_mul(OPS_WEIGHT)
            .saturating_add(self.loads.saturating_mul(LOADS_WEIGHT))
            .saturating_add(self.stores.saturating_mul(STORES_WEIGHT))
            .saturating_add(self.branches.saturating_mul(BRANCHES_WEIGHT))
            .saturating_add(self.calls.saturating_mul(CALLS_WEIGHT))
            .saturating_add(self.allocs.saturating_mul(ALLOCS_WEIGHT))
            .saturating_add(self.alloc_bytes / ALLOC_BYTES_PER_UNIT)
    }
}

impl std::ops::Add for Cost {
    type Output = Self;

    fn add(self, o: Self) -> Self {
        Self {
            ops: self.ops.saturating_add(o.ops),
            loads: self.loads.saturating_add(o.loads),
            stores: self.stores.saturating_add(o.stores),
            branches: self.branches.saturating_add(o.branches),
            calls: self.calls.saturating_add(o.calls),
            allocs: self.allocs.saturating_add(o.allocs),
            alloc_bytes: self.alloc_bytes.saturating_add(o.alloc_bytes),
        }
    }
}

impl std::ops::AddAssign for Cost {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

/// What one kernel row costs per call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowCost {
    pub cost: Cost,
    /// The work depends on the operands' sizes (bytes ops, tuples, allocations by size): `cost`
    /// is the cost of the smallest case, and the row's sites are counted as variable.
    pub variable: bool,
}

/// The result type of rows that build or scan bytes.
const BYTES: &str = "bytes";
/// The result type of rows that build a tuple (a list).
const LIST: &str = "list";

/// One allocation of one word-sized header.
fn allocation() -> Cost {
    Cost {
        allocs: 1,
        alloc_bytes: WORD_BYTES,
        ..Cost::ZERO
    }
}

/// The cost of a row with `effect` and result type `result`. Pure and fact/emit rows are one
/// operation; a read is a load; a write a store; an allocation an allocation. A row whose
/// result is a tuple also allocates one (its items are counted as variable).
#[must_use]
pub fn row_cost(effect: Effect, result: &str) -> RowCost {
    let mut cost = match effect {
        Effect::Pure | Effect::Fact | Effect::Emit => Cost {
            ops: 1,
            ..Cost::ZERO
        },
        Effect::Read => Cost {
            loads: 1,
            ..Cost::ZERO
        },
        Effect::Write => Cost {
            stores: 1,
            ..Cost::ZERO
        },
        Effect::Alloc => allocation(),
    };
    if result == LIST && effect != Effect::Alloc {
        cost += allocation();
    }
    let variable = effect == Effect::Alloc || result == BYTES || result == LIST;
    RowCost { cost, variable }
}

impl Prim {
    /// This row's cost, derived from its effect and result type.
    #[must_use]
    pub fn cost(&self) -> RowCost {
        row_cost(self.effect, self.result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::PRIMS;

    #[test]
    fn counts_add_and_scale() {
        let a = Cost {
            ops: 3,
            loads: 1,
            alloc_bytes: 8,
            ..Cost::ZERO
        };
        let b = Cost {
            ops: 2,
            stores: 4,
            allocs: 1,
            ..Cost::ZERO
        };
        let sum = a + b;
        assert_eq!(
            sum,
            Cost {
                ops: 5,
                loads: 1,
                stores: 4,
                allocs: 1,
                alloc_bytes: 8,
                ..Cost::ZERO
            }
        );
        let mut acc = Cost::ZERO;
        acc += a;
        acc += b;
        assert_eq!(acc, sum);
        assert_eq!(
            a.scale(3),
            Cost {
                ops: 9,
                loads: 3,
                alloc_bytes: 24,
                ..Cost::ZERO
            }
        );
        assert_eq!(a.scale(0), Cost::ZERO);
    }

    #[test]
    fn units_are_the_weighted_sum() {
        let c = Cost {
            ops: 1,
            loads: 1,
            stores: 1,
            branches: 1,
            calls: 1,
            allocs: 1,
            alloc_bytes: 32,
        };
        let want = OPS_WEIGHT
            + LOADS_WEIGHT
            + STORES_WEIGHT
            + BRANCHES_WEIGHT
            + CALLS_WEIGHT
            + ALLOCS_WEIGHT
            + 32 / ALLOC_BYTES_PER_UNIT;
        assert_eq!(c.units(), want);
        assert_eq!(Cost::ZERO.units(), 0);
        assert_eq!((c + c).units(), 2 * want);
    }

    #[test]
    fn rows_follow_their_effect() {
        let pure = row_cost(Effect::Pure, "num");
        assert_eq!(
            pure,
            RowCost {
                cost: Cost {
                    ops: 1,
                    ..Cost::ZERO
                },
                variable: false
            }
        );
        assert_eq!(row_cost(Effect::Read, "any").cost.loads, 1);
        assert_eq!(row_cost(Effect::Write, "any").cost.stores, 1);
        let alloc = row_cost(Effect::Alloc, "int");
        assert_eq!(
            (alloc.cost.allocs, alloc.cost.alloc_bytes, alloc.variable),
            (1, WORD_BYTES, true)
        );
        let tuple = row_cost(Effect::Pure, LIST);
        assert_eq!(
            (tuple.cost.ops, tuple.cost.allocs, tuple.variable),
            (1, 1, true)
        );
        assert!(row_cost(Effect::Pure, BYTES).variable);
    }

    #[test]
    fn every_kernel_row_has_a_cost() {
        for p in PRIMS {
            let c = p.cost();
            assert!(
                c.cost.units() > 0 || p.effect == Effect::Pure && p.result == "num",
                "{} has no cost",
                p.name
            );
        }
        let add = PRIMS.iter().find(|p| p.name == "+").expect("+ is a row");
        assert_eq!(
            add.cost(),
            RowCost {
                cost: Cost {
                    ops: 1,
                    ..Cost::ZERO
                },
                variable: false
            }
        );
    }
}
