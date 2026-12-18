//! Cost semantics: a row's cost in exact instructions (`Ir`), and the promotion rule that prices a unit's compile
//! against the Ir its entries save. The dimensions are newtypes (`quantities`), the calibrated table is `table`, and
//! the arithmetic below is the only place that combines them. Cost adds along composition, so the cheapest plan is an
//! argmin over sums.

mod quantities;
mod table;

pub use quantities::{Bytes, Ir, IrPerByte, Runs};
pub use table::{ByteCost, CALIBRATED, CostKind, CostTable};

use crate::depth::{Depth, DepthCap};

/// Parts per thousand: the unit of `CompileWallShare`, of `Prices::mu_milli` and of `Prices::p_permille`, and the
/// scale of `IrPerByte`.
pub const PER_MILLE: u64 = 1000;

/// The dependency a unit's code rests on. The change that retires it is counted in its class (`vm::cost_facts`),
/// and each class has its own p.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyClass {
    /// A site's operand feedback.
    Feedback,
    /// An object's shape or layout.
    Shape,
    /// A callee's identity: a prototype, a global or a constant root.
    Callee,
}

impl DependencyClass {
    /// The number of classes: one `p` each in `Prices`.
    pub const COUNT: usize = Self::Callee as usize + 1;
}

/// A promotable unit: `ops` bytecodes, each run `trips` times per entry, and `entry` paid on every entry
/// (`CostKind::BodyEntry` for a lane body, `CostKind::RegionEntry` for a loop region), resting on `class`. `ops` is a
/// count of bytecodes; `trips` is the runs per entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub ops: u64,
    pub trips: Runs,
    pub entry: CostKind,
    pub class: DependencyClass,
    /// One observed guest boundary the region may fold per trip during warmup.
    pub linked_call: bool,
}

impl Unit {
    /// A lane body of `ops` ops: one run per entry.
    pub const fn body(ops: u64, class: DependencyClass) -> Self {
        Self { ops, trips: Runs::ONE, entry: CostKind::BodyEntry, class, linked_call: false }
    }

    /// A loop region of `ops` ops whose entries run `trips` iterations each.
    pub const fn region(ops: u64, trips: Runs) -> Self {
        Self { ops, trips, entry: CostKind::RegionEntry, class: DependencyClass::Feedback, linked_call: false }
    }
}

/// The online prices the promotion rule reads (`threshold`). `lambda` is λ = T/M in Ir per resident byte.
/// `mu_milli` is the startup multiplier μ, times 1000: it scales the cost of a promotion while the program has not
/// produced its first result (`vm::cost_facts`). `p_permille[class]` is the chance a unit of `class` is invalidated
/// after warm-up, times 1000. The process measures them (`vm::cost_facts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prices {
    pub lambda: IrPerByte,
    pub mu_milli: u64,
    pub p_permille: [u64; DependencyClass::COUNT],
}

impl Prices {
    /// `p` of `class`, per mille.
    fn p(&self, class: DependencyClass) -> u64 {
        self.p_permille[class as usize]
    }
}

/// The executed Ir per op at each depth, `e_d`, by depth index (`Zero`, `Stencil`, `Full`). `Closed` runs at
/// `Full`'s rate: no promotion leaves it, and the closed world is priced as the open one until it is measured.
const EXEC_KINDS: [CostKind; 3] = [
    CostKind::InterpPerBytecode,
    CostKind::BasePerBytecode,
    CostKind::AheadPerBytecode,
];

/// The rows a promotion into `to` pays per op: its compile (`c`) and its resident bytes (`m`).
const fn promotion_kinds(to: Depth) -> (CostKind, ByteCost) {
    match to {
        Depth::Stencil => (CostKind::CompilePerOpStencil, ByteCost::BytesPerOpStencil),
        Depth::Zero | Depth::Full | Depth::Closed => {
            (CostKind::CompilePerOpFull, ByteCost::BytesPerOpFull)
        }
    }
}

/// `e_d`: the executed Ir per op at `depth`.
fn exec_per_op(table: &CostTable, depth: Depth) -> Ir {
    let index = (depth as usize).min(EXEC_KINDS.len() - 1);
    table.ir(EXEC_KINDS[index])
}

/// The Ir `ops` ops at `depth` execute over `trips` runs: `e_depth ops trips`.
pub fn executed_ir(table: &CostTable, depth: Depth, ops: u64, trips: Runs) -> Ir {
    exec_per_op(table, depth).per_ops(ops) * trips
}

/// The Ir one entry of `unit` saves going from `from` to `to`, net of its entry: `((e_from - e_to) ops + crossing) trips - entry`.
/// `None` where it saves nothing. Saturate positive savings after subtracting the entry
/// cost so increasing work (including an unbounded trip prior) can never revoke repayment.
pub fn entry_saving(table: &CostTable, unit: Unit, from: Depth, to: Depth) -> Option<Ir> {
    let saved = exec_per_op(table, from) - exec_per_op(table, to);
    if saved == Ir::ZERO {
        return None;
    }
    let crossing = if unit.linked_call && from == Depth::Zero {
        table.ir(CostKind::CallGuest)
    } else {
        Ir::ZERO
    };
    saved.net_over(unit.ops, crossing, unit.trips, table.ir(unit.entry))
}

/// Whether one entry of `unit` repays its entry going from `from` to `to`: the Ir it saves exceed its entry's cost.
pub fn repays_entry(table: &CostTable, unit: Unit, from: Depth, to: Depth) -> bool {
    repays_with_probes(table, unit, from, to, Runs::ZERO)
}

/// An entry must also pay for all cache probes left in its residual, including repeats.
pub fn repays_with_probes(table: &CostTable, unit: Unit, from: Depth, to: Depth, probes: Runs) -> bool {
    entry_saving(table, unit, from, to)
        .is_some_and(|net| net > table.ir(CostKind::ProbeRead) * probes)
}

/// Whether `entries` entries running `iterations` iterations total save enough going from `from` to `to`
/// to repay `unit.entry` per entry, `ProbeRead` per dynamic probe per iteration, and `ExitReplay` per early exit.
pub fn repays_window(
    table: &CostTable,
    unit: Unit,
    from: Depth,
    to: Depth,
    (entries, iterations): (Runs, Runs),
    probes: u64,
    early_exits: Runs,
) -> bool {
    let saved = exec_per_op(table, from) - exec_per_op(table, to);
    if saved == Ir::ZERO {
        return false;
    }
    let crossing = if unit.linked_call && from == Depth::Zero {
        table.ir(CostKind::CallGuest)
    } else {
        Ir::ZERO
    };
    let gross = (u128::from(saved.0) * u128::from(unit.ops) + u128::from(crossing.0))
        .saturating_mul(u128::from(iterations.0));
    let probe_cost = (u128::from(table.ir(CostKind::ProbeRead).0) * u128::from(probes))
        .saturating_mul(u128::from(iterations.0));
    let entry_cost = u128::from(table.ir(unit.entry).0) * u128::from(entries.0);
    let exit_cost = u128::from(table.ir(CostKind::ExitReplay).0) * u128::from(early_exits.0);
    gross > probe_cost.saturating_add(entry_cost).saturating_add(exit_cost)
}

/// The entries after which promoting `unit` from `from` to `to` pays (deterministic ski rental, 2-competitive):
/// `R* = mu ((1+p) c_to + lambda m_to) ops / saving`, with `c_to` the compile share (`CompileWallShare` of the compile
/// row) and `saving` the Ir an entry saves (`entry_saving`), in exact integer arithmetic rounded up. `Runs::ZERO` where
/// `to` is not deeper, `Runs::MAX` where the unit does not repay its entry.
pub fn threshold(table: &CostTable, prices: &Prices, unit: Unit, from: Depth, to: Depth) -> Runs {
    if to <= from {
        return Runs::ZERO;
    }
    let Some(saving) = entry_saving(table, unit, from, to) else {
        return Runs::MAX;
    };
    let (compile, bytes) = promotion_kinds(to);
    // Per op, scaled by PER_MILLE^2: the compile's (1+p) and wall share, and lambda's per-mille scale.
    let compile_ir = u128::from(table.ir(compile).0) * u128::from(table.compile_wall_share());
    let per_op = u128::from(PER_MILLE + prices.p(unit.class)) * compile_ir
        + u128::from(PER_MILLE) * u128::from(prices.lambda.0) * u128::from(table.bytes(bytes).0);
    // mu's per-mille scale completes PER_MILLE^3, the scale of the saving's denominator.
    let outlay = per_op * u128::from(unit.ops) * u128::from(prices.mu_milli);
    let scale = u128::from(PER_MILLE).pow(SCALE_FACTORS) * u128::from(saving.0);
    u64::try_from(outlay.div_ceil(scale)).map(Runs).unwrap_or(Runs::MAX)
}

/// The per-mille factors the saving's denominator carries: the (1+p) price, the wall share and lambda's scale in
/// `threshold`, then mu's, so the denominator is `PER_MILLE^SCALE_FACTORS`.
const SCALE_FACTORS: u32 = 3;

/// Depth `from` may skip: a promotion to `Stencil` from `Zero` is skipped when `R*_{0->1} >= R*_{0->2} / 2`
/// (`2 R*_{0->1} >= R*_{0->2}`) and `Full` is allowed, so the function goes straight to full facts.
const SKIP_FACTOR: u64 = 2;

/// The thresholds of one unit under one set of prices: the entries each promotion step needs (`threshold`). A pure
/// function of `(table, prices, unit)`; a memo caches it and recomputes it when the unit or the prices change (the
/// table is the process's calibration, fixed for the process), so an entry's decision compares its count against
/// these numbers and computes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    zero_to_stencil: Runs,
    zero_to_full: Runs,
    stencil_to_full: Runs,
}

impl Gate {
    /// The thresholds of `unit` at `prices` under `table`.
    pub fn of(table: &CostTable, prices: &Prices, unit: Unit) -> Self {
        Self {
            zero_to_stencil: threshold(table, prices, unit, Depth::Zero, Depth::Stencil),
            zero_to_full: threshold(table, prices, unit, Depth::Zero, Depth::Full),
            stencil_to_full: threshold(table, prices, unit, Depth::Stencil, Depth::Full),
        }
    }

    /// Only a zero-depth unit can take the stencil step. If full is also
    /// allowed, a reachable stencil is strictly cheaper (see `SKIP_FACTOR`).
    fn stencil_first(&self, at: Depth, cap: DepthCap) -> bool {
        at == Depth::Zero
            && cap.allows(Depth::Stencil)
            && (!cap.allows(Depth::Full) || self.zero_to_stencil.scaled(SKIP_FACTOR) < self.zero_to_full)
    }

    /// An absent step differs from one priced at `Runs::MAX`: the latter
    /// admits a forced request but the former cannot be selected.
    fn full(&self, at: Depth, cap: DepthCap) -> Option<Runs> {
        if !cap.allows(Depth::Full) {
            return None;
        }
        match at {
            Depth::Zero => Some(self.zero_to_full),
            Depth::Stencil => Some(self.stencil_to_full),
            Depth::Full | Depth::Closed => None,
        }
    }

    /// A borrowed memo only needs to know whether it can stay in place.
    /// The owning decision consumes the target of the same promotion.
    #[inline]
    pub fn promotion(&self, at: Depth, runs: Runs, cap: DepthCap) -> Option<Depth> {
        if self.full(at, cap).is_some_and(|due| runs >= due) {
            Some(Depth::Full)
        } else if runs >= self.zero_to_stencil && self.stencil_first(at, cap) {
            Some(Depth::Stencil)
        } else {
            None
        }
    }

    /// The deepest reachable step paid for by `runs`, or the current depth.
    #[inline]
    pub fn next(&self, at: Depth, runs: Runs, cap: DepthCap) -> Depth {
        self.promotion(at, runs, cap).unwrap_or(at)
    }

    /// The first run count at which this unit can move, or `Runs::MAX`.
    #[inline]
    pub fn first_move(&self, at: Depth, cap: DepthCap) -> Runs {
        if self.stencil_first(at, cap) {
            self.zero_to_stencil
        } else {
            self.full(at, cap).unwrap_or(Runs::MAX)
        }
    }
}

#[cfg(test)]
mod tests;
