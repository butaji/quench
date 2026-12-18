//! The cost model (spec concept 6): machine-independent counts of the work a kernel row or a
//! residual function does, and one scalar, `units()`, that weighs them.
//!
//! Decisions are made in units, never in nanoseconds. The counts are the facts; the weights
//! below are placeholders that another pass calibrates against callgrind instruction counts.
//! Each kernel row's cost is derived from its effect class and result type (`Prim::cost`), so
//! the kernel table is the only list of rows. A residual function's cost is in `residual`.

pub mod residual;

use crate::kernel::prim_costs;
use crate::kernel::{Effect, Prim};

/// Units (Ir) of one ALU or compare operation: the fitted weight (`quench-bench/lua/primitives/
/// cost-fit.json`, from `tools/fit-cost.py`) and the base of the scale.
pub const OPS_WEIGHT: u64 = 59;
/// Units (Ir) of one cell load (fitted with the ridge prior of one operation).
pub const LOADS_WEIGHT: u64 = 233;
/// Units (Ir) of one cell store (fitted with the ridge prior of one operation).
pub const STORES_WEIGHT: u64 = 207;
/// Units (Ir) of one branch tested (fitted with the ridge prior of one operation).
pub const BRANCHES_WEIGHT: u64 = 231;
/// Units (Ir) of one residual function call (with its return).
pub const CALLS_WEIGHT: u64 = 617;
/// Units (Ir) of one allocation.
pub const ALLOCS_WEIGHT: u64 = 539;
/// Bytes of one word: the size of a tuple slot, a cell slot and a closure capture.
pub const WORD_BYTES: u64 = 8;
/// The divisor that makes two costs their midpoint.
const HALF: u64 = 2;
/// The number of counts in a `Cost` (the order of `Cost::fields`).
pub const COST_FIELDS: usize = 7;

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

    /// The counts in field order (the image's encoding of a cost).
    #[must_use]
    pub fn fields(self) -> [u64; COST_FIELDS] {
        [self.ops, self.loads, self.stores, self.branches, self.calls, self.allocs, self.alloc_bytes]
    }

    /// The cost of counts in field order (the inverse of `fields`).
    #[must_use]
    pub fn from_fields(f: [u64; COST_FIELDS]) -> Self {
        let [ops, loads, stores, branches, calls, allocs, alloc_bytes] = f;
        Self { ops, loads, stores, branches, calls, allocs, alloc_bytes }
    }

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

    /// The halfway cost between `self` and `o` (fields rounded down): the expected cost of an
    /// entry whose branch is not known.
    #[must_use]
    pub fn midpoint(self, o: Self) -> Self {
        let (a, b) = (self.fields(), o.fields());
        Self::from_fields(std::array::from_fn(|i| a[i].saturating_add(b[i]) / HALF))
    }

    /// The scalar the model compares by, in units (Ir): the counts weighted by the `*_WEIGHT`
    /// constants. Bytes are not weighted: an allocation costs its `ALLOCS_WEIGHT`.
    #[must_use]
    pub const fn units(&self) -> u64 {
        self.ops
            .saturating_mul(OPS_WEIGHT)
            .saturating_add(self.loads.saturating_mul(LOADS_WEIGHT))
            .saturating_add(self.stores.saturating_mul(STORES_WEIGHT))
            .saturating_add(self.branches.saturating_mul(BRANCHES_WEIGHT))
            .saturating_add(self.calls.saturating_mul(CALLS_WEIGHT))
            .saturating_add(self.allocs.saturating_mul(ALLOCS_WEIGHT))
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

/// The overhead of one residual call (with its return): what inlining a callee saves.
pub const CALL: Cost = Cost {
    calls: 1,
    ..Cost::ZERO
};

/// The result type of rows that build or scan bytes.
const BYTES: &str = "bytes";
/// The result type of rows that build a tuple (a list).
const LIST: &str = "list";

/// What one call of a kernel row costs on the time, memory and startup axes. Measured by the
/// calibrator (`calibrate.rs`, written to `kernel/prim_costs.rs`) or, for rows it cannot sample,
/// the value declared from the row's effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    /// Ir of one call (units) on the smallest operands.
    pub ir: u64,
    /// Ir per item the call walks (a list, bytes or cells); 0 for rows of fixed size.
    pub ir_per_item: u64,
    /// Bytes one call allocates.
    pub alloc_bytes: u64,
    /// Bytes allocated per item the call walks.
    pub alloc_bytes_per_item: u64,
    /// Bytes one call leaves live (its result or the cells it fills).
    pub retained_bytes: u64,
    /// Code pages the first call touches (cold start).
    pub cold_pages: u64,
}

impl Price {
    /// A price from its fields, in the order of the struct (the generated table's entries).
    #[must_use]
    pub const fn new(ir: u64, ir_per_item: u64, alloc_bytes: u64, alloc_bytes_per_item: u64, retained_bytes: u64, cold_pages: u64) -> Self {
        Self { ir, ir_per_item, alloc_bytes, alloc_bytes_per_item, retained_bytes, cold_pages }
    }
}

/// What one kernel row is: its price, its structural counts (the residual cost model's view),
/// and whether its work depends on operand sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimCost {
    pub price: Price,
    /// The structural work of one call: its operations, loads, stores and allocations.
    pub counts: Cost,
    /// The work depends on the operands' sizes (bytes ops, tuples, allocations by size): the
    /// costs above are the smallest case, and the row's sites are counted as variable.
    pub variable: bool,
}

/// Whether `s` is the string `want` (usable in const code).
const fn is(s: &str, want: &str) -> bool {
    let (a, b) = (s.as_bytes(), want.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The structure of a row, derived once from its effect and result type: which counts it has and
/// whether its work depends on operand sizes. Pure and fact/emit rows are one operation; a read is a
/// load; a write a store; an allocation an allocation. A row whose result is a tuple also allocates
/// one. Computed in the kernel table's initializer, so a run reads the flags and never compares
/// strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowShape {
    pub ops: bool,
    pub loads: bool,
    pub stores: bool,
    pub allocs: bool,
    /// The work depends on the operands' sizes.
    pub variable: bool,
}

/// The shape of a row of `effect` and result type `result` (see `RowShape`).
#[must_use]
pub const fn row_shape(effect: Effect, result: &str) -> RowShape {
    let allocs = matches!(effect, Effect::Alloc) || is(result, LIST);
    RowShape {
        ops: matches!(effect, Effect::Pure | Effect::Fact | Effect::Emit),
        loads: matches!(effect, Effect::Read),
        stores: matches!(effect, Effect::Write),
        allocs,
        variable: allocs || is(result, BYTES),
    }
}

/// The price of a row before measurement: its structure's units and bytes, nothing else.
#[must_use]
pub const fn declared_price(effect: Effect, result: &str) -> Price {
    let shape = row_shape(effect, result);
    let alloc_bytes = if shape.allocs { WORD_BYTES } else { 0 };
    let counts = Cost { ops: shape.ops as u64, loads: shape.loads as u64, stores: shape.stores as u64, allocs: shape.allocs as u64, alloc_bytes, ..Cost::ZERO };
    Price {
        ir: counts.units(),
        ir_per_item: 0,
        alloc_bytes,
        alloc_bytes_per_item: 0,
        retained_bytes: 0,
        cold_pages: 0,
    }
}

/// The slot of the row `name` in the price table, resolved at compile time (the kernel table stores
/// it, so a run reads a price by index). A row with no entry is a compile error: run
/// `quench-qc --calibrate` to add it.
#[must_use]
pub const fn price_slot(name: &str) -> u16 {
    let mut i = 0;
    while i < prim_costs::PRICES.len() {
        if is(prim_costs::PRICES[i].0, name) {
            return i as u16;
        }
        i += 1;
    }
    panic!("no price for a kernel row: run quench-qc --calibrate")
}

impl Prim {
    /// This row's cost: its structure, and its price (measured, or declared) from the table.
    #[must_use]
    pub fn cost(&self) -> PrimCost {
        let price = prim_costs::PRICES[usize::from(self.slot)].2;
        let shape = self.shape;
        let counts = Cost {
            ops: u64::from(shape.ops),
            loads: u64::from(shape.loads),
            stores: u64::from(shape.stores),
            allocs: u64::from(shape.allocs),
            alloc_bytes: price.alloc_bytes,
            ..Cost::ZERO
        };
        PrimCost { price, counts, variable: shape.variable }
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
        let want = OPS_WEIGHT + LOADS_WEIGHT + STORES_WEIGHT + BRANCHES_WEIGHT + CALLS_WEIGHT + ALLOCS_WEIGHT;
        assert_eq!(c.units(), want);
        assert_eq!(Cost::ZERO.units(), 0);
        assert_eq!((c + c).units(), 2 * want);
    }

    #[test]
    fn rows_follow_their_effect() {
        let pure = row_shape(Effect::Pure, "num");
        assert_eq!((pure.ops, pure.allocs, pure.variable), (true, false, false));
        assert!(row_shape(Effect::Read, "any").loads);
        assert!(row_shape(Effect::Write, "any").stores);
        let alloc = row_shape(Effect::Alloc, "int");
        assert_eq!((alloc.allocs, alloc.variable), (true, true));
        let tuple = row_shape(Effect::Pure, LIST);
        assert_eq!((tuple.ops, tuple.allocs, tuple.variable), (true, true, true));
        assert!(row_shape(Effect::Pure, BYTES).variable);
    }

    #[test]
    fn every_kernel_row_has_a_cost() {
        for p in PRIMS {
            let c = p.cost();
            assert!(
                c.price.ir > 0 || p.effect == Effect::Pure && p.result == "num",
                "{} has no cost",
                p.name
            );
        }
        let add = PRIMS.iter().find(|p| p.name == "+").expect("+ is a row");
        assert_eq!(add.cost().counts, Cost { ops: 1, ..Cost::ZERO });
        assert!(add.cost().price.ir > 0);
    }
}
