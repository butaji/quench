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
        Self { ir: self.ir.saturating_mul(times) }
    }
}

impl Add for Cost {
    type Output = Cost;
    fn add(self, other: Cost) -> Cost {
        Cost { ir: self.ir.saturating_add(other.ir) }
    }
}
