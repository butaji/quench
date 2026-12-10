//! The cost of a residual method call's dispatch: a compare chain or a table, priced in milli-Ir, the cheaper picked.

use super::INDIRECT_MISS_MILLI_IR;

/// The milli-Ir of a compare and its branch, and of a table's address and entry loads: 2 Ir each.
const COMPARE_MILLI_IR: u64 = 2_000;

/// How a residual method call on a union of classes reaches its method (`aot::residual::union_emit::dispatch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidualDispatch {
    /// The class word compared with each class but the last, one direct call per arm.
    Compares,
    /// One load from a table of the methods by the class word and one indirect call.
    Table,
}

impl ResidualDispatch {
    /// The expected cost of one call through this dispatch on a union of `classes` classes calling `functions`
    /// distinct methods, in milli-Ir, receivers spread evenly. A compare and its branch are 2 Ir, and the arm of the
    /// i-th class (from 0) is reached after `min(i + 1, classes - 1)` of them; a history predictor learns the chain
    /// (p4's compares miss 89 times in 2M calls). The table is its address and entry loads, 2 Ir, plus an indirect
    /// miss (`INDIRECT_MISS_MILLI_IR`) each time the target changes, `(functions - 1) / functions` of the calls.
    pub fn cost(self, classes: u64, functions: u64) -> u64 {
        match self {
            Self::Compares => {
                let reached: u64 = (0..classes)
                    .map(|i| (i + 1).min(classes.saturating_sub(1)))
                    .sum();
                COMPARE_MILLI_IR * reached / classes.max(1)
            }
            Self::Table => {
                COMPARE_MILLI_IR
                    + INDIRECT_MISS_MILLI_IR * functions.saturating_sub(1) / functions.max(1)
            }
        }
    }

    /// The cheaper dispatch for a union of `classes` classes calling `functions` distinct methods (pick = argmin cost):
    /// compares while the chain costs less than the table's misses, which on the calibrated miss is up to 15 classes.
    pub fn pick(classes: u64, functions: u64) -> Self {
        [Self::Compares, Self::Table]
            .into_iter()
            .min_by_key(|dispatch| dispatch.cost(classes, functions))
            .unwrap_or(Self::Compares)
    }
}
